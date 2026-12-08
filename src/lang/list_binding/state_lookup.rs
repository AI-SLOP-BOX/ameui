use super::*;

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
