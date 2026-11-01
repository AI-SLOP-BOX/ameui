use super::*;

impl Parser {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_widget_diagnostics(
        &self,
        widget: &Widget,
        state_types: &HashMap<String, AmeType>,
        actions: &HashMap<String, Vec<Assignment>>,
        host_actions: &HashSet<String>,
        host_action_types: &HashMap<String, AmeType>,
        bindings: &HashSet<String>,
        components: &HashMap<String, Component>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        collection_types: &HashMap<String, String>,
    ) -> Vec<Diagnostic> {
        const MAX_DIAGNOSTICS: usize = 32;
        let mut local_host_types = host_action_types.clone();
        let result = super::lower::validate_widget(
            widget,
            state_types,
            actions,
            host_actions,
            &mut local_host_types,
            bindings,
            components,
            &mut Vec::new(),
            records,
            collection_types,
        );
        let Err(message) = result else {
            return Vec::new();
        };

        let mut nested = Vec::new();
        match widget {
            Widget::ForEach {
                collection,
                item_name,
                body,
                ..
            }
            | Widget::VirtualList {
                collection,
                item_name,
                body,
                ..
            } => {
                if let Some(fields) = collection_types
                    .get(collection)
                    .and_then(|record_name| records.get(record_name))
                {
                    let mut item_types = state_types.clone();
                    item_types.insert(item_name.clone(), AmeType::ListRecord);
                    for (field, ty) in fields {
                        item_types.insert(format!("{item_name}.{field}"), *ty);
                    }
                    nested.extend(self.collect_widget_diagnostics(
                        body,
                        &item_types,
                        actions,
                        host_actions,
                        host_action_types,
                        bindings,
                        components,
                        records,
                        collection_types,
                    ));
                }
            }
            _ => {}
        }
        for child in validation_children(widget) {
            nested.extend(self.collect_widget_diagnostics(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                records,
                collection_types,
            ));
            if nested.len() >= MAX_DIAGNOSTICS {
                nested.truncate(MAX_DIAGNOSTICS);
                break;
            }
        }

        // A container normally returns its first child's error. When that
        // same error is found below, report the leaf errors once; retain a
        // distinct container error (for example invalid dimensions) too.
        if nested.is_empty()
            || !nested
                .iter()
                .any(|diagnostic| diagnostic.message == message)
        {
            nested.insert(0, self.validation_error(message));
        }
        nested.truncate(MAX_DIAGNOSTICS);
        nested
    }
}
