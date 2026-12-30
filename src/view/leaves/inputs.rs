use super::super::{builder::build_node, *};

pub(super) fn try_build_input_leaf(
    view: View,
    id: ViewId,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<Result<(ViewKind, Vec<ViewNode>), View>, ViewBuildError> {
    let built = match view {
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
            if !stepper.step.is_finite() || stepper.step <= 0.0 {
                return Err(ViewBuildError::InvalidTree(
                    "stepper step must be finite and greater than zero".to_owned(),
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
        View::Button(mut button) => {
            if button.press_handling != ButtonPressHandling::Both {
                actions
                    .button_press_handling
                    .insert(id, button.press_handling);
            }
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
                    custom_radius: button.custom_radius,
                    custom_padding: button.custom_padding,
                    custom_background: button.custom_background,
                    custom_border: button.custom_border,
                    custom_text_color: button.custom_text_color,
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
                    strikethrough: checkbox.strikethrough,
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
            if let Some(action) = field.on_submit_value.take() {
                actions.text_submission_values.insert(id, action);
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
                    select_all_on_focus: field.select_all_on_focus,
                    scrub: field.scrub,
                    leading_icon: field.leading_icon,
                    autofocus: field.autofocus,
                    borderless: field.borderless,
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
        other => return Ok(Err(other)),
    };
    Ok(Ok(built))
}
