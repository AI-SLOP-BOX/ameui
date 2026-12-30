use super::*;

pub(super) fn validate_kind_details_tail(node: &ViewNode) -> Result<(), String> {
    match &node.kind {
        ViewKind::ScrollView {
            height, scroll_to, ..
        } if *height == 0
            || *height > 16_384
            || scroll_to.is_some_and(|offset| !(-1..=9_007_199_254_740_991).contains(&offset)) =>
        {
            return Err("scroll view height or command is outside the supported range".to_owned());
        }
        ViewKind::HorizontalScrollView {
            width, scroll_to, ..
        } if *width == 0
            || *width > 32768
            || scroll_to.is_some_and(|offset| !(-1..=9_007_199_254_740_991).contains(&offset)) =>
        {
            return Err(
                "horizontal scroll view width or command is outside the supported range".to_owned(),
            );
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
        ViewKind::Slider {
            track_color,
            active_color,
            thumb_color,
            track_thickness,
            height,
            ..
        } if [track_color, active_color, thumb_color]
            .into_iter()
            .flatten()
            .any(|color| {
                color.strip_prefix('#').is_none_or(|hex| {
                    hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
            })
            || track_thickness
                .is_some_and(|value| !value.is_finite() || !(2.0..=24.0).contains(&value))
            || height.is_some_and(|value| !value.is_finite() || !(16.0..=96.0).contains(&value)) =>
        {
            return Err("slider style colors or dimensions are invalid".to_owned());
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
        ViewKind::TextField {
            debounce_ms: Some(debounce_ms),
            ..
        } if *debounce_ms > 5000 => {
            return Err("text field debounce must be between 0 and 5000 ms".to_owned());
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
        ViewKind::Timeline {
            interaction_actions,
            ..
        } if interaction_actions.values().any(String::is_empty) => {
            return Err("timeline interaction action IDs must not be empty".to_owned());
        }
        _ => {}
    }
    Ok(())
}

pub(super) const MAX_CONTEXT_MENU_ITEMS: usize = 256;

pub(super) fn context_menu_item_valid(item: &crate::view::ContextMenuItem) -> bool {
    if item.separator {
        return true;
    }
    if item.label.trim().is_empty() || item.label.chars().count() > 256 {
        return false;
    }
    if !item.submenu.is_empty() {
        return item.submenu.len() <= MAX_CONTEXT_MENU_ITEMS
            && item.submenu.iter().all(context_menu_item_valid);
    }
    !item.action_id.trim().is_empty() && item.action_id.chars().count() <= 256
}
