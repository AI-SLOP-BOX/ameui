#[path = "validate_details_tail.rs"]
mod validate_details_tail;
use validate_details_tail::{MAX_CONTEXT_MENU_ITEMS, context_menu_item_valid};

use super::*;

pub(super) fn validate_kind_details(node: &ViewNode) -> Result<(), String> {
    match &node.kind {
        ViewKind::CardStyled {
            padding, spacing, ..
        } if padding.is_some_and(|value| value > 256)
            || spacing.is_some_and(|value| value > 256) =>
        {
            return Err("styled Card padding and spacing must be between 0 and 256".to_owned());
        }
        ViewKind::CardStyled {
            hover_color,
            hover_border_color,
            hover_strength,
            ..
        } if [hover_color.as_deref(), hover_border_color.as_deref()]
            .into_iter()
            .flatten()
            .any(|value| {
                let Some(hex) = value.strip_prefix('#') else {
                    return true;
                };
                !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            || hover_strength
                .is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value)) =>
        {
            return Err("Card hover color or strength is invalid".to_owned());
        }
        ViewKind::CardStyled { hover_scale, .. }
            if hover_scale
                .is_some_and(|value| !value.is_finite() || !(0.8..=1.2).contains(&value)) =>
        {
            return Err("Card hover scale must be between 0.8 and 1.2".to_owned());
        }
        ViewKind::CardStyled {
            hover_duration_ms, ..
        } if hover_duration_ms.is_some_and(|value| !(1..=10_000).contains(&value)) => {
            return Err("Card hover duration must be between 1 and 10000 ms".to_owned());
        }
        ViewKind::CardStyled {
            hover_elevation, ..
        } if hover_elevation
            .is_some_and(|value| !value.is_finite() || !(0.0..=64.0).contains(&value)) =>
        {
            return Err("Card hover elevation must be between 0 and 64".to_owned());
        }
        ViewKind::CardStyled { border_width, .. }
            if border_width
                .is_some_and(|value| !value.is_finite() || !(0.0..=32.0).contains(&value)) =>
        {
            return Err("Card border width must be between 0 and 32".to_owned());
        }
        // REQ-441: smoothing is a fraction; reject NaN/inf/out-of-range so the
        // paint path can rely on the clamped value being meaningful.
        ViewKind::CardStyled {
            radius: Some(radius),
            ..
        } if !radius.is_finite() || *radius < 0.0 => {
            return Err("Card radius must be finite and non-negative".to_owned());
        }
        ViewKind::CardStyled {
            corner_smoothing, ..
        } if corner_smoothing
            .is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value)) =>
        {
            return Err("Card corner smoothing must be between 0 and 1".to_owned());
        }
        // REQ-449: shadow geometry must be finite; the paint path already
        // falls back to black for a malformed `#RRGGBB` color.
        ViewKind::CardStyled { shadows, .. }
            if shadows.as_ref().is_some_and(|effects| {
                effects.inner.as_ref().is_some_and(|inner| {
                    !inner.blur.is_finite()
                        || inner.blur < 0.0
                        || !inner.offset.iter().all(|value| value.is_finite())
                }) || effects.soft.as_ref().is_some_and(|soft| {
                    !soft.key_blur.is_finite()
                        || soft.key_blur < 0.0
                        || !soft.ambient_blur.is_finite()
                        || soft.ambient_blur < 0.0
                        || !soft.key_offset.iter().all(|value| value.is_finite())
                })
            }) =>
        {
            return Err("Card shadow blur and offset must be finite and non-negative".to_owned());
        }
        ViewKind::Button {
            sort_field_binding,
            sort_descending_binding,
            ..
        } if sort_field_binding
            .as_ref()
            .is_some_and(|binding| binding.is_empty() || binding.len() > 128)
            || sort_descending_binding
                .as_ref()
                .is_some_and(|binding| binding.is_empty() || binding.len() > 128)
            || (sort_descending_binding.is_some() && sort_field_binding.is_none()) =>
        {
            return Err("Table sort button bindings are invalid".to_owned());
        }
        ViewKind::Button {
            swatch_color: Some(color),
            action_id,
            action_value,
            ..
        } if color.strip_prefix('#').is_none_or(|hex| {
            hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
        }) || action_id.is_none()
            || action_value.as_ref() != Some(color) =>
        {
            return Err("ColorSwatches button color or binding action is invalid".to_owned());
        }
        ViewKind::Canvas { canvas_id }
            if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 =>
        {
            return Err("canvas ID must contain 1–128 characters".to_owned());
        }
        ViewKind::DragSource { action_id, payload }
            if action_id.is_empty() || payload.len() > 4096 =>
        {
            return Err(
                "drag source needs a non-empty action ID and payload up to 4096 bytes".to_owned(),
            );
        }
        ViewKind::DropTarget { action_id, .. } if action_id.is_empty() => {
            return Err("drop target action ID must not be empty".to_owned());
        }
        ViewKind::ContextMenu { items } if items.is_empty() => {
            return Err(format!(
                "context menu (node id={}, identity={:?}) must not be empty (got 0 items)",
                node.id.0, node.identity
            ));
        }
        ViewKind::ContextMenu { items } if items.len() > MAX_CONTEXT_MENU_ITEMS => {
            return Err(format!(
                "context menu (node id={}, identity={:?}) has {} items, exceeding the maximum of {MAX_CONTEXT_MENU_ITEMS}",
                node.id.0,
                node.identity,
                items.len()
            ));
        }
        ViewKind::ContextMenu { items }
            if items.iter().any(|item| !context_menu_item_valid(item)) =>
        {
            let index = items
                .iter()
                .position(|item| !context_menu_item_valid(item))
                .unwrap_or(0);
            return Err(format!(
                "context menu (node id={}, identity={:?}) has an invalid item at index {index} of {}",
                node.id.0,
                node.identity,
                items.len()
            ));
        }
        ViewKind::Grid {
            columns, spacing, ..
        } if !(1..=16).contains(columns) || *spacing > 256 => {
            return Err("grid columns must be 1–16 and spacing at most 256".to_owned());
        }
        ViewKind::RelativeWidth {
            width,
            min_width,
            max_width,
        } if !width.is_finite()
            || !(0.0..=4.0).contains(width)
            || min_width.is_some_and(|value| !(1..=32_768).contains(&value))
            || max_width.is_some_and(|value| !(1..=32_768).contains(&value))
            || matches!((min_width, max_width), (Some(min), Some(max)) if min > max) =>
        {
            return Err("relative width width must be a finite fraction from 0 to 4 with ordered 1–32768 pixel bounds".to_owned());
        }
        ViewKind::RelativeFrame {
            height,
            min_height,
            max_height,
        } if !height.is_finite()
            || !(0.0..=4.0).contains(height)
            || min_height.is_some_and(|value| !(1..=32_768).contains(&value))
            || max_height.is_some_and(|value| !(1..=32_768).contains(&value))
            || matches!((min_height, max_height), (Some(min), Some(max)) if min > max) =>
        {
            return Err("relative frame height must be a finite fraction from 0 to 4 with ordered 1–32768 pixel bounds".to_owned());
        }
        ViewKind::GridSpan {
            column,
            row,
            columns,
            rows,
        } if !(1..=16).contains(columns)
            || !(1..=256).contains(rows)
            || column.is_some_and(|value| !(1..=16).contains(&value))
            || row.is_some_and(|value| !(1..=256).contains(&value)) =>
        {
            return Err("grid spans must use 1–16 columns and 1–256 rows".to_owned());
        }
        ViewKind::SplitPane { ratio, .. }
            if !ratio.is_finite() || !(0.05..=0.95).contains(ratio) =>
        {
            return Err("split pane ratio must be finite and between 0.05 and 0.95".to_owned());
        }
        ViewKind::Opacity { opacity, .. }
            if !opacity.is_finite() || !(0.0..=1.0).contains(opacity) =>
        {
            return Err("opacity must be finite and between 0 and 1".to_owned());
        }
        ViewKind::Scale { factor, .. }
            if !factor.is_finite() || !(0.01..=100.0).contains(factor) =>
        {
            return Err("scale factor must be finite and between 0.01 and 100".to_owned());
        }
        ViewKind::Shimmer { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("shimmer duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::PressScale { min_scale }
            if !min_scale.is_finite() || !(0.1..=2.0).contains(min_scale) =>
        {
            return Err("press scale must be finite and in [0.1, 2.0]".to_owned());
        }
        ViewKind::Ripple { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("ripple duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::DragInertia {
            stiffness,
            damping,
            max_offset,
        } if !stiffness.is_finite()
            || !(1.0..=10_000.0).contains(stiffness)
            || !damping.is_finite()
            || !(0.0..=1_000.0).contains(damping)
            || !max_offset.is_finite()
            || !(1.0..=4096.0).contains(max_offset) =>
        {
            return Err("drag inertia parameters are outside their supported ranges".to_owned());
        }
        ViewKind::BorderTracer { speed } if !speed.is_finite() || !(0.0..=16.0).contains(speed) => {
            return Err("border tracer speed must be finite and in [0, 16]".to_owned());
        }
        ViewKind::MotionBlur { spread }
            if !spread.is_finite() || *spread <= 0.0 || *spread > 64.0 =>
        {
            return Err("motion blur spread must be in (0, 64]".to_owned());
        }
        ViewKind::PageCurl { peel_deg }
            if !peel_deg.is_finite() || !(0.0..=80.0).contains(peel_deg) =>
        {
            return Err("page curl peel_deg must be in [0, 80]".to_owned());
        }
        ViewKind::Chain { frequency_hz }
            if !frequency_hz.is_finite() || !(0.1..=8.0).contains(frequency_hz) =>
        {
            return Err("chain frequency must be in [0.1, 8] Hz".to_owned());
        }
        ViewKind::Collision { frequency_hz }
            if !frequency_hz.is_finite() || !(0.05..=8.0).contains(frequency_hz) =>
        {
            return Err("collision frequency must be in [0.05, 8] Hz".to_owned());
        }
        ViewKind::HeightReveal { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("height reveal duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::Minimize { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("minimize duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::RollingNumber { duration_ms, .. }
            if *duration_ms == 0 || *duration_ms > 10_000 =>
        {
            return Err("rolling number duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::ChartLine { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("chart line duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::ProgressMorph { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("progress morph duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::Reveal { duration_ms } if *duration_ms == 0 || *duration_ms > 10_000 => {
            return Err("reveal duration must be in (0, 10000] milliseconds".to_owned());
        }
        ViewKind::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
        } if !frequency_hz.is_finite()
            || !(0.02..=8.0).contains(frequency_hz)
            || !amplitude_rad.is_finite()
            || !(0.0..=1.2).contains(amplitude_rad)
            || !damping_seconds.is_finite()
            || *damping_seconds <= 0.0 =>
        {
            return Err(
                "pendulum frequency must be in [0.02, 8] Hz, amplitude in [0, 1.2] rad, damping > 0"
                    .to_owned(),
            );
        }
        ViewKind::Magnify { max_scale, radius }
            if !max_scale.is_finite()
                || !(1.0..=8.0).contains(max_scale)
                || !radius.is_finite()
                || *radius <= 0.0
                || *radius > 32_768.0 =>
        {
            return Err(
                "magnify max_scale must be in [1, 8] and radius must be in (0, 32768]".to_owned(),
            );
        }
        ViewKind::ZoomLod {
            min_scale,
            max_scale,
        } if !min_scale.is_finite()
            || !max_scale.is_finite()
            || *min_scale < 0.0
            || min_scale > max_scale
            || node.children.len() != 2 =>
        {
            return Err(
                "ZoomLOD requires finite non-negative bounds with min <= max and exactly two branches".to_owned(),
            );
        }
        ViewKind::Positioned {
            top,
            right,
            bottom,
            left,
        } if [top, right, bottom, left]
            .into_iter()
            .flatten()
            .any(|offset| *offset > 32768)
            || (top.is_none() && right.is_none() && bottom.is_none() && left.is_none()) =>
        {
            return Err(
                "Positioned requires at least one edge offset, each at most 32768 logical pixels"
                    .to_owned(),
            );
        }
        ViewKind::Offset { x, y }
            if !(-32_768..=32_768).contains(x) || !(-32_768..=32_768).contains(y) =>
        {
            return Err("Offset shifts must stay within ±32768 logical pixels".to_owned());
        }
        ViewKind::SplitPane {
            animation: Some(animation),
            ..
        } if !(1..=10_000).contains(&animation.duration_ms) => {
            return Err("split pane animation duration must be 1–10,000 ms".to_owned());
        }
        ViewKind::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            ..
        } if *height == 0
            || *height > 32_768
            || *row_height == 0
            || *row_height > 32_768
            || *overscan > 64
            || *total_count > 10_000_000
            || *start_index > *total_count
            || start_index.saturating_add(node.children.len()) > *total_count =>
        {
            return Err(
                "virtual list height/row_height must be within range, overscan at most 64, total_count at most 10_000_000"
                    .to_owned(),
            );
        }
        ViewKind::HorizontalVirtualList {
            width,
            height,
            item_width,
            variable_width,
            overscan,
            total_count,
            start_index,
            ..
        } if *width == 0
            || *width > 32_768
            || *height == 0
            || *height > 32_768
            || (!*variable_width
                && item_width.is_none_or(|value| value == 0 || value > 32_768))
            || *overscan > 64
            || *total_count > 10_000_000
            || *start_index > *total_count =>
        {
            return Err(
                "horizontal virtual list: width/height/item_width must be 1..=32768, overscan at most 64, total_count at most 10_000_000"
                    .to_owned(),
            );
        }
        ViewKind::HorizontalVirtualList {
            overscan,
            total_count,
            start_index,
            ..
        } if *overscan > 64
            || start_index.saturating_add(node.children.len()) > *total_count
            || (*total_count as u128) > 9_007_199_254_740_991_u128 =>
        {
            return Err("horizontal virtual list overscan or start_index out of range".to_owned());
        }
        _ => validate_details_tail::validate_kind_details_tail(node)?,
    }
    Ok(())
}
