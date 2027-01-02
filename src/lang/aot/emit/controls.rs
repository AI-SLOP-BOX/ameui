use super::{Diagnostic, opt_string};

impl super::StaticViewEmitter {
    pub(super) fn emit_control_node(
        &mut self,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        match &node.kind {
            crate::view::ViewKind::Button {
                label,
                icon_name,
                tone,
                size,
                tooltip,
                disabled,
                loading,
                action_id,
                action_value,
                selection_group,
                selection_key,
                selected,
                sort_field_binding,
                sort_descending_binding,
                swatch_color,
                press_scale,
                ..
            } => {
                let mut expr = format!("ame_ui::view::ButtonView::new({label:?})");
                if let Some(icon) = icon_name {
                    expr.push_str(&format!(".icon({icon:?})"));
                }
                match tone {
                    crate::view::ButtonTone::Primary => expr.push_str(".primary()"),
                    crate::view::ButtonTone::Secondary => expr.push_str(".secondary()"),
                    crate::view::ButtonTone::Destructive => expr.push_str(".destructive()"),
                    crate::view::ButtonTone::Ghost => expr.push_str(".ghost()"),
                    crate::view::ButtonTone::Overlay => expr.push_str(".overlay()"),
                }
                match size {
                    crate::view::ButtonSize::Small => expr.push_str(".small()"),
                    crate::view::ButtonSize::Regular => {}
                    crate::view::ButtonSize::Large => expr.push_str(".large()"),
                }
                if let Some(tip) = tooltip {
                    expr.push_str(&format!(".tooltip({tip:?})"));
                }
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if *loading {
                    expr.push_str(".loading(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                if let Some(val) = action_value {
                    expr.push_str(&format!(".action_value({val:?})"));
                }
                if let (Some(group), Some(key)) = (selection_group, selection_key) {
                    expr.push_str(&format!(".selectable({group:?}, {key:?}, {selected:?})"));
                }
                if let Some(field) = sort_field_binding {
                    let desc_expr = match sort_descending_binding {
                        Some(desc) => format!("Some({desc:?}.to_owned())"),
                        None => "None".to_owned(),
                    };
                    expr.push_str(&format!(".table_sort_binding({field:?}, {desc_expr})"));
                }
                if let Some(swatch) = swatch_color {
                    expr.push_str(&format!(".color_swatch({swatch:?}, {selected:?})"));
                }
                if let Some(scale) = press_scale {
                    expr.push_str(&format!(".press_scale({scale:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Button({expr})"));
            }
            crate::view::ViewKind::TextField {
                value,
                placeholder,
                invalid,
                disabled,
                password,
                allow_reveal,
                change_action_id,
                submit_action_id,
                debounce_ms,
                read_only,
                select_stem,
                select_all_on_focus,
                scrub: _,
                leading_icon,
                autofocus,
                borderless,
            } => {
                let mut expr =
                    format!("ame_ui::view::TextFieldView::new({value:?}, {placeholder:?})");
                if *invalid {
                    expr.push_str(".invalid(true)");
                }
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if *password {
                    expr.push_str(".password(true)");
                }
                if *allow_reveal {
                    expr.push_str(".allow_reveal(true)");
                }
                if *read_only {
                    expr.push_str(".read_only(true)");
                }
                if *select_stem {
                    expr.push_str(".select_stem(true)");
                }
                if *select_all_on_focus {
                    expr.push_str(".select_all_on_focus(true)");
                }
                if *autofocus {
                    expr.push_str(".autofocus(true)");
                }
                if *borderless {
                    expr.push_str(".borderless(true)");
                }
                if let Some(ms) = debounce_ms {
                    expr.push_str(&format!(".with_debounce_ms({ms:?})"));
                }
                if let Some(icon) = leading_icon {
                    expr.push_str(&format!(".leading_icon({icon:?})"));
                }
                if let Some(id) = change_action_id {
                    expr.push_str(&format!(".change_action_id({id:?})"));
                }
                if let Some(id) = submit_action_id {
                    expr.push_str(&format!(".submit_action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::TextField({expr})"));
            }
            crate::view::ViewKind::TextArea {
                value,
                placeholder,
                height,
                change_action_id,
                submit_action_id,
                read_only,
            } => {
                let mut expr = format!(
                    "ame_ui::view::TextAreaView::new({value:?}, {placeholder:?}).height({height:?})"
                );
                if *read_only {
                    expr.push_str(".read_only(true)");
                }
                if let Some(id) = change_action_id {
                    expr.push_str(&format!(".change_action_id({id:?})"));
                }
                if let Some(id) = submit_action_id {
                    expr.push_str(&format!(".submit_action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::TextArea({expr})"));
            }
            crate::view::ViewKind::Checkbox {
                label,
                checked,
                indeterminate,
                disabled,
                strikethrough,
                action_id,
            } => {
                let mut expr = format!("ame_ui::view::CheckboxView::new({label:?}, {checked})");
                if *indeterminate {
                    expr.push_str(".indeterminate(true)");
                }
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if !*strikethrough {
                    expr.push_str(".strikethrough(false)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Checkbox({expr})"));
            }
            crate::view::ViewKind::Switch {
                label,
                checked,
                disabled,
                action_id,
            } => {
                let mut expr = format!("ame_ui::view::SwitchView::new({label:?}, {checked})");
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Switch({expr})"));
            }
            crate::view::ViewKind::Slider {
                value,
                min,
                max,
                disabled,
                action_id,
                thumb_color,
                active_color,
                track_color,
                track_thickness,
                height,
            } => {
                let mut expr =
                    format!("ame_ui::view::SliderView::new({value:?}, {min:?}, {max:?})");
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if let Some(c) = thumb_color {
                    expr.push_str(&format!(".thumb_color({c:?})"));
                }
                if let Some(c) = active_color {
                    expr.push_str(&format!(".active_color({c:?})"));
                }
                if let Some(c) = track_color {
                    expr.push_str(&format!(".track_color({c:?})"));
                }
                if let Some(t) = track_thickness {
                    expr.push_str(&format!(".track_thickness({t:?})"));
                }
                if let Some(h) = height {
                    expr.push_str(&format!(".height({h:?})"));
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Slider({expr})"));
            }
            crate::view::ViewKind::Select {
                selected,
                options,
                disabled,
                searchable,
                action_id,
            } => {
                let mut expr = format!(
                    "ame_ui::view::SelectView::new({selected:?}, vec![{}])",
                    options
                        .iter()
                        .map(|o| {
                            if o.disabled {
                                format!(
                                    "ame_ui::view::SelectOption::new({:?}, {:?}).disabled(true)",
                                    o.id, o.label
                                )
                            } else {
                                format!(
                                    "ame_ui::view::SelectOption::new({:?}, {:?})",
                                    o.id, o.label
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if *searchable {
                    expr.push_str(".searchable(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Select({expr})"));
            }
            crate::view::ViewKind::SplitPane {
                axis,
                ratio,
                animation: _,
                action_id,
            } => {
                let (Some(first), Some(second)) = (node.children.first(), node.children.get(1))
                else {
                    return Err(super::diag("split_pane requires two children"));
                };
                let action = opt_string(action_id.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::SplitPane {{ axis: ame_ui::view::StackAxis::{axis:?}, ratio: {ratio:?}, animation: None, action_id: {action}, on_change: None, first: Box::new("
                ));
                self.emit_node(first)?;
                self.output.push_str("), second: Box::new(");
                self.emit_node(second)?;
                self.output.push_str(") }");
            }
            _ => unreachable!("non-control ViewKind routed to emit_control_node"),
        }
        Ok(())
    }
}
