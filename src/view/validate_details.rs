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
                hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        // REQ-441: smoothing is a fraction; reject NaN/inf/out-of-range so the
        // paint path can rely on the clamped value being meaningful.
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
        ViewKind::ContextMenu { items }
            if items.is_empty()
                || items.len() > 64
                || items.iter().any(|item| !context_menu_item_valid(item)) =>
        {
            return Err("context menu items are invalid".to_owned());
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
        ViewKind::BorderTracer { speed } if !speed.is_finite() || !(0.0..=16.0).contains(speed) => {
            return Err("border tracer speed must be finite and in [0, 16]".to_owned());
        }
        ViewKind::MotionBlur { spread } if *spread <= 0.0 || *spread > 64.0 => {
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
        ViewKind::ScrollView {
            height, scroll_to, ..
        } if *height == 0
            || scroll_to.is_some_and(|offset| !(-1..=9_007_199_254_740_991).contains(&offset)) =>
        {
            return Err("scroll view height or command is outside the supported range".to_owned());
        }
        ViewKind::HorizontalScrollView { width, .. } if *width > 32768 => {
            return Err("horizontal scroll view width must be between 1 and 32768 (or 0 for fill)".to_owned());
        }
        ViewKind::MaxWidth { width } if *width == 0 => {
            return Err("maximum width must be greater than zero".to_owned());
        }
        ViewKind::Grow { weight } if !(1..=64).contains(weight) => {
            return Err("grow weight must be between 1 and 64".to_owned());
        }
        ViewKind::TextArea { height, .. } if !(48..=4096).contains(height) => {
            return Err("text area height must be between 48 and 4096".to_owned());
        }
        ViewKind::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
        } if min_width
            .zip(*max_width)
            .is_some_and(|(min, max)| min > max)
            || min_height
                .zip(*max_height)
                .is_some_and(|(min, max)| min > max) =>
        {
            return Err("layout minimum cannot exceed its maximum".to_owned());
        }
        ViewKind::TextSized { size, .. } if !(1..=512).contains(size) => {
            return Err("text size must be between 1 and 512".to_owned());
        }
        ViewKind::TextWeighted { size, .. } if !(1..=512).contains(size) => {
            return Err("text size must be between 1 and 512".to_owned());
        }
        ViewKind::ProgressBar { value } if *value > 100 => {
            return Err("progress value must be between 0 and 100".to_owned());
        }
        ViewKind::Slider {
            value, min, max, ..
        } if !value.is_finite()
            || !min.is_finite()
            || !max.is_finite()
            || min >= max
            || !(max - min).is_finite()
            || value < min
            || value > max =>
        {
            return Err("slider value and finite bounds are invalid".to_owned());
        }
        ViewKind::Select {
            selected, options, ..
        } if options.is_empty()
            || options.len() > 256
            || !options.iter().any(|option| option.id == *selected)
            || options.iter().any(|option| {
                option.id.trim().is_empty()
                    || option.id.chars().count() > 256
                    || option.label.trim().is_empty()
                    || option.label.chars().count() > 1024
            })
            || options.iter().enumerate().any(|(index, option)| {
                options[index + 1..]
                    .iter()
                    .any(|other| other.id == option.id)
            }) =>
        {
            return Err("select options or selected value are invalid".to_owned());
        }
        ViewKind::CommandPalette {
            commands,
            placeholder,
            ..
        } if commands.is_empty()
            || placeholder
                .as_ref()
                .is_some_and(|p| p.chars().count() > 256)
            || commands.len() > 1024
            || commands.iter().any(|command| {
                command.id.trim().is_empty()
                    || command.id.chars().count() > 256
                    || command.label.trim().is_empty()
                    || command.label.chars().count() > 1024
                    || command
                        .hint
                        .as_ref()
                        .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
            })
            || commands.iter().enumerate().any(|(index, command)| {
                commands[index + 1..]
                    .iter()
                    .any(|other| other.id == command.id)
            }) =>
        {
            return Err("command palette commands are invalid".to_owned());
        }
        ViewKind::FontPicker { selected, .. } if selected.chars().count() > 256 => {
            return Err("font picker selected family is invalid".to_owned());
        }
        ViewKind::GradientPicker { angle, stops, .. }
            if *angle > 359
                || !(2..=32).contains(&stops.len())
                || stops.iter().any(|stop| {
                    !stop.position.is_finite()
                        || !(0.0..=100.0).contains(&stop.position)
                        || !stop.color.starts_with('#')
                        || (stop.color.len() != 7 && stop.color.len() != 9)
                        || !stop
                            .color
                            .bytes()
                            .skip(1)
                            .all(|byte| byte.is_ascii_hexdigit())
                }) =>
        {
            return Err("gradient picker angle or stops are invalid".to_owned());
        }
        ViewKind::CurveEditor { points, .. }
            if {
                let in_range = points.iter().all(|point| {
                    point.x.is_finite()
                        && point.y.is_finite()
                        && (0.0..=1.0).contains(&point.x)
                        && (0.0..=1.0).contains(&point.y)
                });
                let min_x = points
                    .iter()
                    .map(|point| point.x)
                    .fold(f32::INFINITY, f32::min);
                let max_x = points
                    .iter()
                    .map(|point| point.x)
                    .fold(f32::NEG_INFINITY, f32::max);
                !(2..=128).contains(&points.len())
                    || !in_range
                    || min_x.abs() > 1e-3
                    || (max_x - 1.0).abs() > 1e-3
            } =>
        {
            return Err("curve editor points are invalid".to_owned());
        }
        ViewKind::Skeleton {
            width,
            height,
            radius,
        } if *width == 0
            || *height == 0
            || *width > 4096
            || *height > 4096
            || *radius > (*width).min(*height) / 2 =>
        {
            return Err("Skeleton dimensions or radius are outside the supported range".to_owned());
        }
        ViewKind::Svg {
            width,
            height,
            source,
            ..
        } if *width == 0
            || *height == 0
            || *width > 4096
            || *height > 4096
            || source.chars().count() > 4_194_304 =>
        {
            return Err(
                "SVG dimensions or source length are outside the supported range".to_owned(),
            );
        }
        ViewKind::Image {
            width,
            height,
            source,
            ..
        } if *width == 0
            || *height == 0
            || *width > 4096
            || *height > 4096
            || source.chars().count() > 4_194_304 =>
        {
            return Err(
                "image dimensions or source length are outside the supported range".to_owned(),
            );
        }
        ViewKind::AssetImage {
            asset_id,
            revision,
            width,
            height,
            ..
        } if asset_id.is_empty()
            || asset_id.chars().count() > 1024
            || *revision > 9_007_199_254_740_991
            || *width == 0
            || *height == 0
            || *width > 4096
            || *height > 4096 =>
        {
            return Err("asset image ID or dimensions are outside the supported range".to_owned());
        }
        ViewKind::Button {
            action_id: Some(action_id),
            ..
        }
        | ViewKind::Checkbox {
            action_id: Some(action_id),
            ..
        }
        | ViewKind::Slider {
            action_id: Some(action_id),
            ..
        }
        | ViewKind::Select {
            action_id: Some(action_id),
            ..
        }
        | ViewKind::CommandPalette {
            action_id: Some(action_id),
            ..
        }
        | ViewKind::SplitPane {
            action_id: Some(action_id),
            ..
        } if action_id.is_empty() => {
            return Err("action IDs must not be empty".to_owned());
        }
        ViewKind::Overlay {
            dismiss_action_id: Some(action_id),
        } if action_id.is_empty() => {
            return Err("overlay dismissal action ID must not be empty".to_owned());
        }
        ViewKind::Button {
            action_value: Some(_),
            action_id: None,
            ..
        } => {
            return Err("button action values require an action ID".to_owned());
        }
        ViewKind::Button {
            icon_name: Some(name),
            ..
        } if name.is_empty()
            || name.len() > 64
            || !crate::icons::names().any(|known| known == name) =>
        {
            return Err(format!("button icon `{name}` is not a built-in Ame icon"));
        }
        ViewKind::Button {
            tooltip: Some(text),
            ..
        } if text.trim().is_empty() || text.chars().count() > 512 => {
            return Err("button tooltips must contain 1–512 characters".to_owned());
        }
        ViewKind::Button {
            action_id,
            selection_group,
            selection_key,
            selected,
            swatch_color,
            ..
        } if selection_group.is_some() != selection_key.is_some()
                    || selection_group
                        .as_ref()
                        .is_some_and(|group| group.is_empty() || group.chars().count() > 128)
                    || selection_key
                        .as_ref()
                        .is_some_and(|key| key.is_empty() || key.chars().count() > 1024)
                    || (selection_group.is_some() && action_id.is_none())
                    // A color swatch derives selection from its color binding instead of a button group.
                    || (*selected && selection_group.is_none() && swatch_color.is_none()) =>
        {
            return Err(
                "selectable buttons require an action and valid group/key metadata".to_owned(),
            );
        }
        ViewKind::TextField {
            change_action_id,
            submit_action_id,
            ..
        } if change_action_id.as_ref().is_some_and(String::is_empty)
            || submit_action_id.as_ref().is_some_and(String::is_empty) =>
        {
            return Err("text field action IDs must not be empty".to_owned());
        }
        ViewKind::Markdown { spans }
            if spans.len() > 2_048
                || spans.iter().any(|span| {
                    span.text.chars().count() > 32_768
                        || (span.style == super::TextSpanStyle::Link) != span.target.is_some()
                        || span.target.as_ref().is_some_and(|target| {
                            target.is_empty()
                                || target.chars().count() > 2_048
                                || target.chars().any(char::is_control)
                        })
                })
                || spans
                    .iter()
                    .map(|span| span.text.chars().count())
                    .sum::<usize>()
                    > 32_768 =>
        {
            return Err("Markdown nodes exceed their span, text, or link-target limits".to_owned());
        }
        ViewKind::TextArea {
            change_action_id,
            submit_action_id,
            ..
        } if change_action_id.as_ref().is_some_and(String::is_empty)
            || submit_action_id.as_ref().is_some_and(String::is_empty) =>
        {
            return Err("text area action IDs must not be empty".to_owned());
        }
        ViewKind::Timeline { interaction_actions, .. }
            if interaction_actions.values().any(String::is_empty) =>
        {
            return Err("timeline interaction action IDs must not be empty".to_owned());
        }
        _ => {}
    }
    Ok(())
}

fn context_menu_item_valid(item: &crate::view::ContextMenuItem) -> bool {
    if item.separator {
        return true;
    }
    if item.label.trim().is_empty() || item.label.chars().count() > 256 {
        return false;
    }
    if !item.submenu.is_empty() {
        return item.submenu.len() <= 64
            && item.submenu.iter().all(context_menu_item_valid);
    }
    !item.action_id.trim().is_empty() && item.action_id.chars().count() <= 256
}
