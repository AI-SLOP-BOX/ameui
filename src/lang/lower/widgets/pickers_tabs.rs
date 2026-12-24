use super::*;

pub(super) fn lower_tabs(
    binding: &str,
    action: &str,
    keep_alive: bool,
    tabs: &[crate::lang::specs::TabItem],
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    let Some(Value::String(selected)) = states.get(binding) else {
        return Err(format!("Tabs selection `{binding}` must be String"));
    };
    if tabs.is_empty() {
        return Err("Tabs requires at least one tab".to_owned());
    }
    let selected_index = tabs.iter().position(|tab| &tab.id == selected).unwrap_or(0);
    let active = &tabs[selected_index];
    let effective = &active.id;
    let buttons = tabs
        .iter()
        .map(|tab| {
            let button = ButtonView::new(render_template(&tab.label, states)?)
                .small()
                .action_id(resolve_action_id(states, action))
                .action_value(&tab.id)
                .selectable(format!("tabs:{binding}"), &tab.id, &tab.id == effective);
            Ok(View::Button(if &tab.id == effective {
                button.primary()
            } else {
                button.secondary()
            }))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if keep_alive {
        let children: Vec<View> = tabs
            .iter()
            .map(|tab| lower_widget(&tab.content, states, components, component_stack))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Stack {
                    axis: StackAxis::Horizontal,
                    spacing: 6,
                    children: buttons,
                },
                View::KeepAlive {
                    selected: selected_index as u32,
                    children,
                },
            ],
        })
    } else {
        Ok(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Stack {
                    axis: StackAxis::Horizontal,
                    spacing: 6,
                    children: buttons,
                },
                View::ForEach(vec![(
                    StableKey::String(effective.clone()),
                    lower_widget(&active.content, states, components, component_stack)?,
                )]),
            ],
        })
    }
}
