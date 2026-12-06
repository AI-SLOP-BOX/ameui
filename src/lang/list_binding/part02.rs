pub use super::*;

/// Validates a single record against a record schema without touching the
/// surrounding list, used by `apply_list_patch` to reject bad edits before
/// any state is mutated. Field-level shape mismatch returns a string safe to
/// embed in a diagnostic; key-field uniqueness is validated by the caller on
/// the fully patched list.
pub fn validate_patch_record(
    record: &Value,
    record_fields: &HashMap<String, AmeType>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> Result<(), String> {
    let Value::Record(values) = record else {
        return Err(format!("patch record expected Record, got {}", record.type_name()));
    };
    let mut expected_names: Vec<&str> = record_fields.keys().map(String::as_str).collect();
    expected_names.sort_unstable();
    for name in &expected_names {
        if !values.contains_key(*name) {
            return Err(format!("patch record missing field `{name}`"));
        }
    }
    if values.len() > record_fields.len() {
        let mut extra_names: Vec<&str> = values
            .keys()
            .map(String::as_str)
            .filter(|name| !record_fields.contains_key(*name))
            .collect();
        extra_names.sort_unstable();
        if let Some(extra) = extra_names.first() {
            return Err(format!("patch record unexpected field `{extra}`"));
        }
    }
    for name in expected_names {
        let ty = &record_fields[name];
        if let Some(value) = values.get(name)
            && !value_matches_type(ty, None, value, records, enum_variants)
        {
            return Err(format!(
                "patch record field `{name}`: expected {}, got {}",
                ty.name(),
                value.type_name()
            ));
        }
    }
    Ok(())
}

pub fn validate_list_record_binding(
    value: &Value,
    record_fields: &HashMap<String, AmeType>,
    key_fields: &[String],
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> Result<(), ListBindingValidationError> {
    let Value::List(items) = value else {
        return Err(ListBindingValidationError::TypeMismatch);
    };
    let mut seen_keys: Vec<HashSet<String>> = key_fields
        .iter()
        .map(|_| HashSet::with_capacity(items.len().min(4096)))
        .collect();
    let mut first_key_error = None;
    for (item_index, item) in items.iter().enumerate() {
        let Value::Record(values) = item else {
            return Err(ListBindingValidationError::FieldMismatch(format!(
                "[{item_index}]: expected Record, got {}",
                item.type_name()
            )));
        };
        let mut expected_names: Vec<&str> = record_fields.keys().map(String::as_str).collect();
        expected_names.sort_unstable();
        for field_name in &expected_names {
            if !values.contains_key(*field_name) {
                return Err(ListBindingValidationError::FieldMismatch(format!(
                    "[{item_index}]: missing field `{field_name}`"
                )));
            }
        }
        if values.len() > record_fields.len() {
            let mut extra_names: Vec<&str> = values
                .keys()
                .map(String::as_str)
                .filter(|field_name| !record_fields.contains_key(*field_name))
                .collect();
            extra_names.sort_unstable();
            if let Some(extra) = extra_names.first() {
                return Err(ListBindingValidationError::FieldMismatch(format!(
                    "[{item_index}]: unexpected field `{extra}`"
                )));
            }
        }
        for field_name in expected_names {
            let ty = &record_fields[field_name];
            if let Some(field_value) = values.get(field_name)
                && !value_matches_type(ty, None, field_value, records, enum_variants)
            {
                return Err(ListBindingValidationError::FieldMismatch(format!(
                    "[{item_index}].{field_name}: expected {}, got {}",
                    ty.name(),
                    field_value.type_name()
                )));
            }
        }
        for (index, key_field) in key_fields.iter().enumerate() {
            let Some(value) = values.get(key_field) else {
                // Record shape validation above normally catches this. Keep a
                // specific key diagnostic if an inconsistent schema reaches
                // this path.
                first_key_error.get_or_insert_with(|| {
                    format!("VirtualList key field `{key_field}` is missing from an item")
                });
                continue;
            };
            let key = match value {
                Value::String(value) => format!("s:{value}"),
                Value::Int(value) => format!("i:{value}"),
                _ => {
                    first_key_error.get_or_insert_with(|| {
                        format!("VirtualList key `{key_field}` must be String or Int")
                    });
                    continue;
                }
            };
            if !seen_keys[index].insert(key.clone()) {
                first_key_error
                    .get_or_insert_with(|| format!("VirtualList contains duplicate key `{key}`"));
            }
        }
    }
    if let Some(message) = first_key_error {
        return Err(ListBindingValidationError::Key(message));
    }
    Ok(())
}

pub fn validate_virtual_list_keys(items: &[Value], key_field: &str) -> Result<(), String> {
    let mut seen = HashSet::with_capacity(items.len().min(4096));
    for item in items {
        let Value::Record(fields) = item else {
            return Err("VirtualList source contains a non-record item".to_owned());
        };
        let key = match fields.get(key_field) {
            Some(Value::String(value)) => format!("s:{value}"),
            Some(Value::Int(value)) => format!("i:{value}"),
            Some(_) => {
                return Err(format!(
                    "VirtualList key `{key_field}` must be String or Int"
                ));
            }
            None => {
                return Err(format!(
                    "VirtualList key field `{key_field}` is missing from an item"
                ));
            }
        };
        if !seen.insert(key.clone()) {
            return Err(format!("VirtualList contains duplicate key `{key}`"));
        }
    }
    Ok(())
}

pub fn collect_virtual_list_key_fields(widget: &Widget, output: &mut HashMap<String, Vec<String>>) {
    if let Widget::VirtualList {
        collection,
        key_field,
        ..
    }
    | Widget::Table {
        collection,
        key_field,
        ..
    } = widget
    {
        let fields = output.entry(collection.clone()).or_default();
        if !fields.contains(key_field) {
            fields.push(key_field.clone());
        }
    }
    for child in parser::validation_children(widget) {
        collect_virtual_list_key_fields(child, output);
    }
}

/// Records the declared option IDs of every `Select`/`DropdownButton` so the
/// runtime can reject host writes that would leave the binding on a value
/// the widget cannot represent (see AmeRuntime::set_binding).
/// Records every `.toast(on_success: ..., on_failure: ..., priority: ...)`
/// binding against the innermost `Button { action: ... }` it wraps, so the
/// runtime can propose a toast when the action resolves (success or failure).
pub fn collect_toast_proposals(widget: &Widget, output: &mut HashMap<String, ActionToastBinding>) {
    if let Widget::NotificationToast {
        on_success,
        on_failure,
        priority,
        retry_action,
        cancel_action,
        child,
    } = widget
        && let Some(action) = find_innermost_button_action(child)
    {
        output.insert(
            action,
            ActionToastBinding {
                on_success: on_success.clone(),
                on_failure: on_failure.clone(),
                priority: priority.unwrap_or(crate::notification::ToastPriority::Normal),
                retry_action: retry_action.clone(),
                cancel_action: cancel_action.clone(),
            },
        );
    }
    for child in parser::validation_children(widget) {
        collect_toast_proposals(child, output);
    }
}

/// Toast outcome binding collected from `.toast(...)` modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionToastBinding {
    pub on_success: Option<String>,
    pub on_failure: Option<String>,
    pub priority: crate::notification::ToastPriority,
    pub retry_action: Option<String>,
    pub cancel_action: Option<String>,
}

pub fn find_innermost_button_action(widget: &Widget) -> Option<String> {
    if let Widget::Button { action, .. } = widget {
        return Some(action.clone());
    }
    for child in parser::validation_children(widget) {
        if let Some(found) = find_innermost_button_action(child) {
            return Some(found);
        }
    }
    None
}

pub fn collect_select_option_ids(widget: &Widget, output: &mut HashMap<String, Vec<String>>) {
    if let Widget::Select {
        binding, options, ..
    } = widget
    {
        let ids = output.entry(binding.clone()).or_default();
        for option in options {
            if !ids.contains(&option.id) {
                ids.push(option.id.clone());
            }
        }
    }
    for child in parser::validation_children(widget) {
        collect_select_option_ids(child, output);
    }
}

pub fn has_windowed_descendant(
    widget: &Widget,
    components: &HashMap<String, Component>,
    visiting: &mut HashSet<String>,
) -> bool {
    let mut stack = vec![widget];
    while let Some(node) = stack.pop() {
        if matches!(
            node,
            Widget::Tree { .. }
                | Widget::Table { .. }
                | Widget::ForEach { height: Some(_), .. }
                | Widget::VirtualList { .. }
                | Widget::HorizontalVirtualList { .. }
        ) {
            return true;
        }
        if let Widget::ComponentCall { name, .. } = node
            && visiting.insert(name.clone())
        {
            if let Some(def) = components.get(name)
                && has_windowed_descendant(&def.body, components, visiting)
            {
                return true;
            }
            visiting.remove(name);
        }
        for child in parser::validation_children(node) {
            stack.push(child);
        }
    }
    false
}

pub fn collect_virtual_tree_sources(widget: &Widget, output: &mut Vec<String>) {
    if let Widget::Tree { source_id, .. }
    | Widget::Table { source_id, .. }
    | Widget::ForEach {
        source_id,
        height: Some(_),
        ..
    }
    | Widget::VirtualList { source_id, .. }
    | Widget::HorizontalVirtualList { source_id, .. } = widget
    {
        output.push(source_id.clone());
    }
    for child in parser::validation_children(widget) {
        collect_virtual_tree_sources(child, output);
    }
}

/// Collect every binding path the widget tree may read. Used to key the
/// component memo: any generation change of a collected binding invalidates
/// cached subtrees (REQ-231). Conservative by construction — it scans the
/// Debug dump for `Expr::Variable(...)` (positional completeness), the
/// template placeholders of every text-like widget (shared `widget_templates`
/// walker), and the binding fields of every widget that carries one.
pub fn collect_binding_reads(widget: &Widget, output: &mut BTreeSet<String>) {
    for template in crate::lang::parser::validation::widget_templates(widget) {
        collect_template_reads(template, output);
    }
    // Any expression variable anywhere in the subtree. This is the
    // completeness net for expression fields spread over ~120 widget
    // variants (`Scale.factor`, `Indent.depth`, `Offset.x`, `Diff` sources…).
    let dump = format!("{widget:?}");
    let mut remainder = dump.as_str();
    while let Some(start) = remainder.find("Variable(\"") {
        remainder = &remainder[start + "Variable(\"".len()..];
        let Some(end) = remainder.find('"') else {
            break;
        };
        output.insert(remainder[..end].to_owned());
        remainder = &remainder[end + 1..];
    }
    collect_binding_walk(widget, output);
}

pub fn collect_template_reads(template: &str, output: &mut BTreeSet<String>) {
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        remainder = &remainder[start + 1..];
        let Some(end) = remainder.find('}') else {
            break;
        };
        let placeholder = remainder[..end].trim();
        remainder = &remainder[end + 1..];
        let mut name = placeholder;
        // plural selector: the argument is a binding reference
        if let Some(open) = name.find('[')
            && let Some(close) = name.find(']')
        {
            let plural_argument = name[open + 1..close].trim();
            if !plural_argument.is_empty() {
                output.insert(plural_argument.to_owned());
            }
            name = name[..open].trim();
        }
        // format specifier: strip `:.NNf` / `:NN` etc.
        if let Some(colon) = name.find(':') {
            name = name[..colon].trim();
        }
        if name.starts_with("t.") {
            continue; // localization key, not a binding
        }
        let name = name.trim();
        if !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
        {
            output.insert(name.to_owned());
        }
    }
}

pub fn collect_binding_walk(widget: &Widget, output: &mut BTreeSet<String>) {
    match widget {
        Widget::ForEach { collection, .. }
        | Widget::VirtualList { collection, .. }
        | Widget::HorizontalVirtualList { collection, .. }
        | Widget::Tree { collection, .. }
        | Widget::EmptyState { collection, .. } => {
            output.insert(collection.clone());
        }
        Widget::Table {
            collection,
            filter,
            sort_field,
            sort_descending,
            selection,
            column_widths,
            ..
        } => {
            output.insert(collection.clone());
            output.extend(
                [
                    filter,
                    sort_field,
                    sort_descending,
                    selection,
                    column_widths,
                ]
                .into_iter()
                .flatten()
                .cloned(),
            );
        }
        Widget::SplitPane { binding, .. }
        | Widget::Opacity { binding, .. }
        | Widget::Slider { binding, .. }
        | Widget::ColorPicker { binding, .. }
        | Widget::Stepper { binding, .. }
        | Widget::Timeline { binding, .. }
        | Widget::DatePicker { binding, .. }
        | Widget::ValueSlider { binding, .. }
        | Widget::DragValue { binding, .. }
        | Widget::Knob { binding, .. }
        | Widget::Select { binding, .. }
        | Widget::FontPicker { binding, .. }
        | Widget::GradientPicker { binding, .. }
        | Widget::CurveEditor { binding, .. }
        | Widget::Tabs { binding, .. }
        | Widget::TextField { binding, .. }
        | Widget::TextArea { binding, .. }
        | Widget::Checkbox { binding, .. }
        | Widget::Switch { binding, .. }
        | Widget::Rating { binding, .. }
        | Widget::AsyncBoundary { binding, .. }
        | Widget::EditableText { binding, .. }
        | Widget::DockSpace { binding, .. } => {
            output.insert(binding.clone());
        }
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            ..
        } => {
            output.insert(value_binding.clone());
            output.insert(unit_binding.clone());
        }
        Widget::ColorSwatches { binding, .. } => {
            output.insert(binding.clone());
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            ..
        } => {
            output.insert(category_binding.clone());
            output.insert(search_binding.clone());
        }
        Widget::MultiSplit { ratio_bindings, .. } => {
            for name in ratio_bindings {
                output.insert(name.clone());
            }
        }
        Widget::ScrollView {
            follow_binding,
            scroll_binding,
            ..
        } => {
            for name in [follow_binding, scroll_binding].into_iter().flatten() {
                output.insert(name.clone());
            }
        }
        Widget::FormField {
            error_binding: Some(name),
            ..
        } => {
            output.insert(name.clone());
        }
        _ => {}
    }
    for child in parser::validation_children(widget) {
        collect_binding_walk(child, output);
    }
}

impl StateLookup for HashMap<String, Value> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self, name)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }
}

pub struct ScopedState<'a, 'slot> {
    pub parent: &'a dyn StateLookup,
    pub local: HashMap<String, Value>,
    pub slot: Option<(&'slot Widget, &'a dyn StateLookup)>,
}

impl<'a, 'slot> ScopedState<'a, 'slot> {
    pub fn new(parent: &'a dyn StateLookup) -> Self {
        Self {
            parent,
            local: HashMap::new(),
            slot: None,
        }
    }

    pub fn insert(&mut self, name: &str, value: Value) {
        if let Some(existing) = self.local.get_mut(name) {
            *existing = value;
        } else {
            self.local.insert(name.to_owned(), value);
        }
    }
}

impl StateLookup for ScopedState<'_, '_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(&self.local, name).or_else(|| self.parent.get(name))
    }

    fn note(&self, message: &str) {
        self.parent.note(message);
    }
    fn is_lazy_binding(&self, name: &str) -> bool {
        self.parent.is_lazy_binding(name)
    }

    fn last_valid_select(&self, binding: &str) -> Option<String> {
        self.parent.last_valid_select(binding)
    }

    fn remember_select(&self, binding: &str, id: &str) {
        self.parent.remember_select(binding, id);
    }

    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        // Materials are app-scoped; component parameters shadow only bindings.
        self.parent.material(name)
    }

    fn modifier_pressed(&self, key: ModifierKey) -> bool {
        self.parent.modifier_pressed(key)
    }

    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        self.slot.or_else(|| self.parent.slot_binding())
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn localized_plural(&self, key: &str, count: f64) -> Option<String> {
        self.parent.localized_plural(key, count)
    }

    fn virtual_list_range_with_id(&self, source: &str) -> Option<(String, Option<Range<usize>>)> {
        self.parent.virtual_list_range_with_id(source)
    }

    fn virtual_list_total(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_total(source)
    }

    fn virtual_list_window_start(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_window_start(source)
    }

    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        self.parent.virtual_list_keys_validated(source, key_field)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        source_id: &str,
        collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
        filter: Option<&Expr>,
        sort_by: Option<&str>,
        sort_descending: bool,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(
            source_id,
            collection,
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            filter,
            sort_by,
            sort_descending,
        )
    }
}

impl<S: StateLookup + ?Sized> StateLookup for RecordScope<'_, S> {
    fn get(&self, name: &str) -> Option<&Value> {
        if name == self.item_name {
            return Some(self.item);
        }
        if let Some(field) = name
            .strip_prefix(self.item_name)
            .and_then(|suffix| suffix.strip_prefix('.'))
            && let Value::Record(fields) = self.item
            && let Some(value) = record_field_at_path(fields, field)
        {
            return Some(value);
        }
        self.parent.get(name)
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn localized_plural(&self, key: &str, count: f64) -> Option<String> {
        self.parent.localized_plural(key, count)
    }

    fn virtual_list_range_with_id(&self, source: &str) -> Option<(String, Option<Range<usize>>)> {
        self.parent.virtual_list_range_with_id(source)
    }

    fn virtual_list_total(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_total(source)
    }

    fn virtual_list_window_start(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_window_start(source)
    }

    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        self.parent.virtual_list_keys_validated(source, key_field)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        source_id: &str,
        collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
        filter: Option<&Expr>,
        sort_by: Option<&str>,
        sort_descending: bool,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(
            source_id,
            collection,
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            filter,
            sort_by,
            sort_descending,
        )
    }
}
