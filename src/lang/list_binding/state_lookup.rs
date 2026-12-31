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
    pub slots: Vec<(String, &'slot Widget, &'a dyn StateLookup)>,
}

impl<'a, 'slot> ScopedState<'a, 'slot> {
    pub fn new(parent: &'a dyn StateLookup) -> Self {
        Self {
            parent,
            local: HashMap::new(),
            slots: Vec::new(),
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

    fn binding_generation(&self, name: &str) -> Option<u64> {
        self.parent.binding_generation(name)
    }

    fn component_memo_lookup(
        &self,
        key: &crate::lang::ComponentMemoKey,
    ) -> Option<Arc<crate::view::ViewNode>> {
        self.parent.component_memo_lookup(key)
    }

    fn component_memo_store(
        &self,
        key: crate::lang::ComponentMemoKey,
        node: Arc<crate::view::ViewNode>,
    ) {
        self.parent.component_memo_store(key, node);
    }

    fn component_dependencies(&self, component: &str) -> Arc<BTreeSet<String>> {
        self.parent.component_dependencies(component)
    }

    fn slot_binding_named(&self, name: &str) -> Option<(&Widget, &dyn StateLookup)> {
        self.slots
            .iter()
            .find(|(slot_name, _, _)| slot_name == name)
            .map(|(_, widget, states)| (*widget, *states))
            .or_else(|| self.parent.slot_binding_named(name))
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

    fn tree_visible_indices(
        &self,
        items: &[Value],
        spec: TreeVisibilitySpec<'_>,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(items, spec)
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
        self.parent.material(name)
    }

    fn modifier_pressed(&self, key: ModifierKey) -> bool {
        self.parent.modifier_pressed(key)
    }

    fn binding_generation(&self, name: &str) -> Option<u64> {
        self.parent.binding_generation(name)
    }

    fn component_memo_lookup(
        &self,
        key: &crate::lang::ComponentMemoKey,
    ) -> Option<Arc<crate::view::ViewNode>> {
        self.parent.component_memo_lookup(key)
    }

    fn component_memo_store(
        &self,
        key: crate::lang::ComponentMemoKey,
        node: Arc<crate::view::ViewNode>,
    ) {
        self.parent.component_memo_store(key, node);
    }

    fn component_dependencies(&self, component: &str) -> Arc<BTreeSet<String>> {
        self.parent.component_dependencies(component)
    }

    fn slot_binding_named(&self, name: &str) -> Option<(&Widget, &dyn StateLookup)> {
        self.parent.slot_binding_named(name)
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

    fn tree_visible_indices(
        &self,
        items: &[Value],
        spec: TreeVisibilitySpec<'_>,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(items, spec)
    }
}
