use super::super::*;

pub(super) fn try_build_editor_leaf(
    view: View,
    id: ViewId,
    actions: &mut ActionRegistry,
) -> Result<Result<(ViewKind, Vec<ViewNode>), View>, ViewBuildError> {
    let built = match view {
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
                    autofocus: palette.autofocus,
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
        other => return Ok(Err(other)),
    };
    Ok(Ok(built))
}
