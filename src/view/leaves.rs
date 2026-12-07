use super::{builder::build_node, *};

pub(super) fn build_leaves(
    view: View,
    id: ViewId,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<(ViewKind, Vec<ViewNode>), ViewBuildError> {
    Ok(match view {
        View::Scale {
            factor,
            animation,
            child,
        } => {
            if !factor.is_finite() || !(0.01..=100.0).contains(&factor) {
                return Err(ViewBuildError::InvalidTree(
                    "scale factor must be finite and between 0.01 and 100".to_owned(),
                ));
            }
            (
                ViewKind::Scale { factor, animation },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Magnify {
            max_scale,
            radius,
            child,
        } => {
            if !max_scale.is_finite() || !(1.0..=8.0).contains(&max_scale) {
                return Err(ViewBuildError::InvalidTree(
                    "magnify max_scale must be finite and between 1.0 and 8.0".to_owned(),
                ));
            }
            if !radius.is_finite() || radius <= 0.0 || radius > 32_768.0 {
                return Err(ViewBuildError::InvalidTree(
                    "magnify radius must be finite and in (0, 32768]".to_owned(),
                ));
            }
            (
                ViewKind::Magnify { max_scale, radius },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Padding { insets, child } => (
            ViewKind::Padding { insets },
            vec![build_node(*child, next_id, actions, &identity.child_slot(0))?],
        ),
        View::MaxWidth { width, child } => (
            ViewKind::MaxWidth { width },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
            child,
        } => (
            ViewKind::LayoutLimits {
                min_width,
                max_width,
                min_height,
                max_height,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::ForEach(children) => {
            // REQ-500: reject hostile expansions before node/ID allocation.
            if children.len() > crate::cap_policy::MAX_FOR_ENTRIES {
                return Err(ViewBuildError::InvalidTree(
                    crate::cap_policy::for_each_limit_message(children.len()),
                ));
            }
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;
                let safe_integer = match &key {
                    StableKey::Integer(value) => value.unsigned_abs() <= MAX_SAFE_JSON_INTEGER,
                    StableKey::Unsigned(value) => *value <= MAX_SAFE_JSON_INTEGER,
                    StableKey::String(_) => true,
                };
                if !safe_integer {
                    return Err(ViewBuildError::UnsafeIntegerKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                if !seen.insert(key.clone()) {
                    return Err(ViewBuildError::DuplicateKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                nodes.push(build_node(
                    child,
                    next_id,
                    actions,
                    &identity.child_key(key),
                )?);
            }
            (ViewKind::ForEach, nodes)
        }
        View::If {
            condition,
            then_view,
            else_view,
        } => {
            let (branch, active_view) = if condition {
                (ConditionalBranch::Then, Some(*then_view))
            } else {
                (ConditionalBranch::Else, else_view.map(|view| *view))
            };
            let children = active_view
                .map(|child| {
                    build_node(child, next_id, actions, &identity.branch(branch))
                        .map(|node| vec![node])
                })
                .transpose()?
                .unwrap_or_default();
            (ViewKind::Conditional { branch }, children)
        }
        View::Text(text) => (ViewKind::Text(text), Vec::new()),
        View::SelectableText(text) => (ViewKind::SelectableText(text), Vec::new()),
        View::Markdown(spans) => (ViewKind::Markdown { spans }, Vec::new()),
        View::Canvas(canvas_id) => {
            if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "canvas ID must contain 1–128 characters".to_owned(),
                ));
            }
            (ViewKind::Canvas { canvas_id }, Vec::new())
        }
        View::Title(text) => (ViewKind::Title(text), Vec::new()),
        View::Caption(text) => (ViewKind::Caption(text), Vec::new()),
        View::TextSized { text, size, role, line_height, decoration } => (
            ViewKind::TextSized { text, size, role, line_height, decoration },
            Vec::new(),
        ),
        View::TextWeighted { text, size, role, weight, line_height, decoration } => (
            ViewKind::TextWeighted { text, size, role, weight, line_height, decoration },
            Vec::new(),
        ),
        View::ProgressBar(value) => (ViewKind::ProgressBar { value }, Vec::new()),
        View::DatePicker(mut picker) => {
            let date = picker.date;
            if crate::view::parse_iso_date(&date).is_none() {
                return Err(ViewBuildError::InvalidTree(
                    "date picker state must use a valid YYYY-MM-DD date".to_owned(),
                ));
            }
            if let Some(action) = picker.on_change.take() {
                actions.date_changes.insert(id, action);
            }
            (
                ViewKind::DatePicker {
                    date,
                    action_id: picker.action_id.take(),
                },
                Vec::new(),
            )
        }
        View::Pagination(pagination) => {
            if pagination.page < 1 || pagination.page > pagination.total_pages.max(1) {
                return Err(ViewBuildError::InvalidTree(format!(
                    "pagination page {} must be within 1..={}",
                    pagination.page,
                    pagination.total_pages.max(1)
                )));
            }
            (
                ViewKind::Pagination {
                    page: pagination.page,
                    total_pages: pagination.total_pages,
                    action_id: pagination.action_id,
                },
                Vec::new(),
            )
        }
        View::Accordion(accordion) => {
            if accordion.header.trim().is_empty() || accordion.header.chars().count() > 256 {
                return Err(ViewBuildError::InvalidTree(
                    "accordion header must contain 1–256 characters".to_owned(),
                ));
            }
            (
                ViewKind::Accordion {
                    header: accordion.header,
                    expanded: accordion.expanded,
                },
                vec![build_node(
                    *accordion.body,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Knob(knob) => super::constructors::lower_knob(knob)?,
        View::Stepper(mut stepper) => {
            if !stepper.value.is_finite()
                || !stepper.min.is_finite()
                || !stepper.max.is_finite()
                || stepper.min > stepper.max
            {
                return Err(ViewBuildError::InvalidTree(
                    "stepper bounds must be finite with min <= max".to_owned(),
                ));
            }
            stepper.value = stepper.value.clamp(stepper.min, stepper.max);
            if let Some(action) = stepper.on_change.take() {
                actions.stepper_changes.insert(id, action);
            }
            (
                ViewKind::Stepper {
                    value: stepper.value,
                    step: stepper.step,
                    min: stepper.min,
                    max: stepper.max,
                    disabled: stepper.disabled,
                    action_id: stepper.action_id.take(),
                },
                Vec::new(),
            )
        }
        View::Badge(badge) => {
            if badge.text.trim().is_empty() || badge.text.chars().count() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "badge text must contain 1–128 characters".to_owned(),
                ));
            }
            (
                ViewKind::Badge {
                    text: badge.text,
                    tone: badge.tone,
                },
                Vec::new(),
            )
        }
        View::Timeline(mut timeline) => {
            if !timeline.playhead.is_finite()
                || !timeline.duration.is_finite()
                || timeline.duration < 0.0
            {
                return Err(ViewBuildError::InvalidTree(
                    "timeline playhead and duration must be finite with duration >= 0".to_owned(),
                ));
            }
            if let Some(zoom) = timeline.zoom
                && (!zoom.is_finite() || zoom < 0.1 || zoom > 20_000.0)
            {
                return Err(ViewBuildError::InvalidTree(
                    "timeline zoom must be finite within 0.1..=20000 px/s".to_owned(),
                ));
            }
            if timeline.height < 32 || timeline.height > 4096 {
                return Err(ViewBuildError::InvalidTree(
                    "timeline height must be within 32..=4096".to_owned(),
                ));
            }
            if timeline.markers.len() > 1024
                || timeline
                    .markers
                    .iter()
                    .any(|marker| !marker.time.is_finite() || marker.label.trim().is_empty())
            {
                return Err(ViewBuildError::InvalidTree(
                    "timeline markers must have finite times and non-empty labels".to_owned(),
                ));
            }
            let clamp_region =
                |region: Option<(f64, f64)>| -> Result<Option<(f64, f64)>, ViewBuildError> {
                    let Some((start, end)) = region else {
                        return Ok(None);
                    };
                    if !start.is_finite() || !end.is_finite() {
                        return Err(ViewBuildError::InvalidTree(
                            "timeline regions must be finite".to_owned(),
                        ));
                    }
                    let s = start.clamp(0.0, timeline.duration);
                    let e = end.clamp(0.0, timeline.duration);
                    Ok(Some((s.min(e), s.max(e))))
                };
            let loop_region = clamp_region(timeline.loop_region)?;
            let selection = clamp_region(timeline.selection)?;
            if let Some(action) = timeline.on_scrub.take() {
                actions.timeline_scrubs.insert(id, action);
            }
            if let Some(action) = timeline.on_zoom.take() {
                actions.timeline_zooms.insert(id, action);
            }
            if let Some(action) = timeline.on_pan.take() {
                actions.timeline_pans.insert(id, action);
            }
            if let Some(action) = timeline.on_navigation.take() {
                actions.timeline_navigations.insert(id, action);
            }
            if let Some(action) = timeline.on_marker_move.take() {
                actions.timeline_marker_moves.insert(id, action);
            }
            if let Some(action) = timeline.on_marker_range_change.take() {
                actions.timeline_marker_range_changes.insert(id, action);
            }
            if let Some(action) = timeline.on_marker_add.take() {
                actions.timeline_marker_adds.insert(id, action);
            }
            if let Some(action) = timeline.on_marker_delete.take() {
                actions.timeline_marker_deletes.insert(id, action);
            }
            if let Some(action) = timeline.on_loop_region_change.take() {
                actions.timeline_loop_changes.insert(id, action);
            }
            if let Some(action) = timeline.on_selection_change.take() {
                actions.timeline_selection_changes.insert(id, action);
            }
            (
                ViewKind::Timeline {
                    playhead: timeline.playhead.clamp(0.0, timeline.duration),
                    duration: timeline.duration,
                    height: timeline.height,
                    ruler_height: timeline.ruler_height,
                    header_indent: timeline.header_indent,
                    axis: timeline.axis,
                    time_signature_changes: timeline.time_signature_changes,
                    zoom: timeline.zoom,
                    offset: timeline.offset,
                    markers: timeline
                        .markers
                        .into_iter()
                        .map(|marker| TimelineMarkerSpec {
                            time: marker.time,
                            label: marker.label,
                            end: marker.end,
                            color: marker.color,
                        })
                        .collect(),
                    loop_region,
                    loop_gesture_band: timeline.loop_gesture_band,
                    selection,
                    interaction_actions: timeline.interaction_actions,
                    disabled: timeline.disabled,
                    action_id: timeline.action_id,
                },
                Vec::new(),
            )
        }
        View::ColorPicker(mut picker) => {
            let color = picker.color;
            if !crate::view::is_valid_hex_color(&color) {
                return Err(ViewBuildError::InvalidTree(
                    "color picker state must use #RRGGBB".to_owned(),
                ));
            }
            if let Some(action) = picker.on_change.take() {
                actions.color_changes.insert(id, action);
            }
            (
                ViewKind::ColorPicker {
                    color,
                    action_id: picker.action_id.take(),
                },
                Vec::new(),
            )
        }
        View::Slider(mut slider) => {
            if !slider.min.is_finite()
                || !slider.max.is_finite()
                || slider.min >= slider.max
                || !(slider.max - slider.min).is_finite()
            {
                return Err(ViewBuildError::InvalidTree(
                    "slider bounds must be finite and min must be less than max".to_owned(),
                ));
            }
            if !slider.value.is_finite() {
                return Err(ViewBuildError::InvalidTree(
                    "slider value must be finite".to_owned(),
                ));
            }
            slider.value = slider.value.clamp(slider.min, slider.max);
            if let Some(action) = slider.on_change.take() {
                actions.slider_changes.insert(id, action);
            }
            if let Some(action) = slider.on_release.take() {
                actions.slider_releases.insert(id, action);
            }
            (
                ViewKind::Slider {
                    value: slider.value,
                    min: slider.min,
                    max: slider.max,
                    disabled: slider.disabled,
                    action_id: slider.action_id,
                    thumb_color: slider.thumb_color,
                    active_color: slider.active_color,
                    track_color: slider.track_color,
                    track_thickness: slider.track_thickness,
                    height: slider.height,
                },
                Vec::new(),
            )
        }
        View::Select(mut select) => {
            if select.options.is_empty() || select.options.len() > 256 {
                return Err(ViewBuildError::InvalidTree(
                    "select must contain between 1 and 256 options".to_owned(),
                ));
            }
            let mut option_ids = HashSet::new();
            if select.options.iter().any(|option| {
                option.id.trim().is_empty()
                    || option.id.chars().count() > 256
                    || option.label.trim().is_empty()
                    || option.label.chars().count() > 1024
                    || !option_ids.insert(option.id.clone())
            }) || !option_ids.contains(&select.selected)
            {
                return Err(ViewBuildError::InvalidTree(
                    "select options need unique IDs and a matching selected value".to_owned(),
                ));
            }
            if let Some(action) = select.on_change.take() {
                actions.select_changes.insert(id, action);
            }
            (
                ViewKind::Select {
                    selected: select.selected,
                    options: select.options,
                    disabled: select.disabled,
                    searchable: select.searchable,
                    action_id: select.action_id,
                },
                Vec::new(),
            )
        }
        View::CommandPalette(mut palette) => {
            if palette.commands.is_empty() || palette.commands.len() > 1024 {
                return Err(ViewBuildError::InvalidTree(
                    "command palette must contain between 1 and 1024 commands".to_owned(),
                ));
            }
            let mut command_ids = HashSet::new();
            if palette.commands.iter().any(|command| {
                command.id.trim().is_empty()
                    || command.id.chars().count() > 256
                    || command.label.trim().is_empty()
                    || command.label.chars().count() > 1024
                    || command
                        .hint
                        .as_ref()
                        .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                    || !command_ids.insert(command.id.clone())
            }) {
                return Err(ViewBuildError::InvalidTree(
                    "command palette entries need unique non-empty IDs and labels".to_owned(),
                ));
            }
            if palette
                .placeholder
                .as_ref()
                .is_some_and(|placeholder| placeholder.chars().count() > 256)
            {
                return Err(ViewBuildError::InvalidTree(
                    "command palette placeholders must contain at most 256 characters".to_owned(),
                ));
            }
            if let Some(action) = palette.on_query.take() {
                actions.palette_queries.insert(id, action);
            }
            if let Some(action) = palette.on_change.take() {
                actions.palette_selections.insert(id, action);
            }
            (
                ViewKind::CommandPalette {
                    commands: palette.commands,
                    action_id: palette.action_id,
                    placeholder: palette.placeholder,
                },
                Vec::new(),
            )
        }
        View::Diff(diff) => {
            if diff.rows.len() > 20_000 {
                return Err(ViewBuildError::InvalidTree(
                    "diffs must contain at most 20000 rows".to_owned(),
                ));
            }
            (
                ViewKind::Diff {
                    rows: diff.rows,
                    mode: diff.mode,
                },
                Vec::new(),
            )
        }
        View::CurveEditor(mut editor) => {
            let mut points = editor.points;
            points.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
            if points.len() < 2 || points.len() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "curve editors need between 2 and 128 points".to_owned(),
                ));
            }
            if points.first().is_none_or(|point| point.x.abs() > 1e-3)
                || points
                    .last()
                    .is_none_or(|point| (point.x - 1.0).abs() > 1e-3)
            {
                return Err(ViewBuildError::InvalidTree(
                    "curve editor points must pin x = 0 and x = 1 endpoints".to_owned(),
                ));
            }
            if let Some(action) = editor.on_change.take() {
                actions.curve_changes.insert(id, action);
            }
            (
                ViewKind::CurveEditor {
                    points,
                    action_id: editor.action_id,
                },
                Vec::new(),
            )
        }
        View::GradientPicker(mut picker) => {
            if picker.stops.len() < 2 || picker.stops.len() > 32 {
                return Err(ViewBuildError::InvalidTree(
                    "gradient pickers need between 2 and 32 stops".to_owned(),
                ));
            }
            let mut positions = picker.stops.clone();
            positions.sort_by(|a, b| {
                a.position
                    .partial_cmp(&b.position)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for stop in &picker.stops {
                let valid_color = stop.color.starts_with('#')
                    && (stop.color.len() == 7 || stop.color.len() == 9)
                    && stop
                        .color
                        .bytes()
                        .skip(1)
                        .all(|byte| byte.is_ascii_hexdigit());
                if !valid_color {
                    return Err(ViewBuildError::InvalidTree(format!(
                        "gradient stop color `{}` must be #RRGGBB or #RRGGBBAA",
                        stop.color
                    )));
                }
            }
            if let Some(action) = picker.on_change.take() {
                actions.gradient_changes.insert(id, action);
            }
            (
                ViewKind::GradientPicker {
                    angle: picker.angle_degrees,
                    stops: positions,
                    action_id: picker.action_id,
                },
                Vec::new(),
            )
        }
        View::FontPicker(mut picker) => {
            // An empty family means "nothing selected yet"; only bound the
            // length so oversized host strings cannot reach the wire.
            if picker.selected.chars().count() > 256 {
                return Err(ViewBuildError::InvalidTree(
                    "font picker selected family must contain at most 256 characters".to_owned(),
                ));
            }
            if let Some(action) = picker.on_change.take() {
                actions.font_changes.insert(id, action);
            }
            (
                ViewKind::FontPicker {
                    selected: picker.selected,
                    action_id: picker.action_id,
                },
                Vec::new(),
            )
        }
        View::Svg {
            source,
            width,
            height,
            fit,
            primary,
            secondary,
        } => {
            if width == 0 || height == 0 || width > 4096 || height > 4096 {
                return Err(ViewBuildError::InvalidSvgSize { width, height });
            }
            (
                ViewKind::Svg {
                    source,
                    width,
                    height,
                    fit,
                    primary,
                    secondary,
                },
                Vec::new(),
            )
        }
        View::Image {
            source,
            width,
            height,
            fit,
        } => {
            if width == 0 || height == 0 || width > 4096 || height > 4096 {
                return Err(ViewBuildError::InvalidImageSize { width, height });
            }
            (
                ViewKind::Image {
                    source,
                    width,
                    height,
                    fit,
                },
                Vec::new(),
            )
        }
        View::AssetImage {
            asset_id,
            revision,
            width,
            height,
            fit,
        } => {
            if asset_id.is_empty()
                || asset_id.chars().count() > 1024
                || revision > 9_007_199_254_740_991
                || width == 0
                || height == 0
                || width > 4096
                || height > 4096
            {
                return Err(ViewBuildError::InvalidTree(
                    "asset image ID or dimensions are outside the supported range".to_owned(),
                ));
            }
            (
                ViewKind::AssetImage {
                    asset_id,
                    revision,
                    width,
                    height,
                    fit,
                },
                Vec::new(),
            )
        }
        View::Button(mut button) => {
            if let Some(action) = button.on_press.take() {
                actions.actions.insert(id, action);
            }
            let children = button
                .content
                .take()
                .map(|content| {
                    build_node(*content, next_id, actions, &identity.child_slot(0))
                        .map(|child| vec![child])
                })
                .transpose()?
                .unwrap_or_default();
            (
                ViewKind::Button {
                    label: button.label,
                    icon_name: button.icon_name,
                    tone: button.tone,
                    size: button.size,
                    tooltip: button.tooltip,
                    disabled: button.disabled,
                    loading: button.loading,
                    action_id: button.action_id,
                    action_value: button.action_value,
                    selection_group: button.selection_group,
                    selection_key: button.selection_key,
                    selected: button.selected,
                    sort_field_binding: button.sort_field_binding,
                    sort_descending_binding: button.sort_descending_binding,
                    swatch_color: button.swatch_color,
                    press_scale: button.press_scale,
                },
                children,
            )
        }
        View::Checkbox(mut checkbox) => {
            if let Some(action) = checkbox.on_toggle.take() {
                actions.checkbox_changes.insert(id, action);
            }
            (
                ViewKind::Checkbox {
                    label: checkbox.label,
                    checked: checkbox.checked,
                    indeterminate: checkbox.indeterminate,
                    disabled: checkbox.disabled,
                    action_id: checkbox.action_id,
                },
                Vec::new(),
            )
        }
        View::Switch(mut switch) => {
            if let Some(action) = switch.on_toggle.take() {
                actions.checkbox_changes.insert(id, action);
            }
            (
                ViewKind::Switch {
                    label: switch.label,
                    checked: switch.checked,
                    disabled: switch.disabled,
                    action_id: switch.action_id,
                },
                Vec::new(),
            )
        }
        View::TextField(mut field) => {
            if let Some(action) = field.on_change.take() {
                actions.text_changes.insert(id, action);
            }
            if let Some(action) = field.on_submit.take() {
                actions.text_submissions.insert(id, action);
            }
            if let Some(action) = field.on_focus_change.take() {
                actions.text_focus_changes.insert(id, action);
            }
            (
                ViewKind::TextField {
                    value: field.value,
                    placeholder: field.placeholder,
                    invalid: field.invalid,
                    disabled: field.disabled,
                    password: field.password,
                    allow_reveal: field.allow_reveal,
                    change_action_id: field.change_action_id,
                    submit_action_id: field.submit_action_id,
                    debounce_ms: field.debounce_ms,
                    read_only: field.read_only,
                    select_stem: field.select_stem,
                    scrub: field.scrub,
                    leading_icon: field.leading_icon,
                },
                Vec::new(),
            )
        }
        View::TextArea(mut area) => {
            if let Some(action) = area.on_change.take() {
                actions.text_changes.insert(id, action);
            }
            if let Some(action) = area.on_submit.take() {
                actions.text_submissions.insert(id, action);
            }
            (
                ViewKind::TextArea {
                    value: area.value,
                    placeholder: area.placeholder,
                    height: area.height,
                    change_action_id: area.change_action_id,
                    submit_action_id: area.submit_action_id,
                    read_only: area.read_only,
                },
                Vec::new(),
            )
        }
        _ => {
            return Err(ViewBuildError::InvalidTree(
                "layout container was not handled before leaf construction".to_owned(),
            ));
        }
    })
}
