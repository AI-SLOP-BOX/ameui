use super::*;

#[path = "state_lookup/collections.rs"]
mod collections;
#[path = "state_lookup/virtual_list.rs"]
mod virtual_list;

use collections::{
    compute_foreach_row_heights, compute_foreach_selection, compute_tree_visible_indices,
    foreach_selection_dependencies,
};
pub(super) use virtual_list::*;

pub(super) type TreeVisibilityResult = Result<Arc<[usize]>, String>;
pub(super) type TreeVisibilityCache = RefCell<HashMap<String, (u64, TreeVisibilityResult)>>;
pub(super) type ForEachSelectionResult = Result<Arc<[usize]>, String>;
pub(super) type ForEachSelectionCache =
    RefCell<HashMap<String, (Vec<(String, u64)>, ForEachSelectionResult)>>;
pub(super) type ForEachRowHeightCache =
    RefCell<HashMap<String, (Arc<[usize]>, String, u64, Result<Arc<[u32]>, String>)>>;

#[derive(Clone, Copy)]
pub(super) struct ForEachSelectionSpec<'a> {
    pub(super) source_id: &'a str,
    pub(super) collection: &'a str,
    pub(super) item_name: &'a str,
    pub(super) key_field: &'a str,
    pub(super) filter: Option<&'a Expr>,
    pub(super) sort_by: Option<&'a str>,
    pub(super) sort_descending: bool,
    pub(super) validate_keys: bool,
}

pub(super) trait StateLookup {
    fn get(&self, name: &str) -> Option<&Value>;
    fn spacing(&self, token: SpacingToken) -> f64 {
        token.value(crate::theme::SpacingTokens::standard())
    }
    fn material(&self, _name: &str) -> Option<&MaterialSpec> {
        None
    }
    fn viewport_width(&self) -> Option<u32> {
        None
    }
    fn viewport_height(&self) -> Option<u32> {
        None
    }
    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        None
    }
    fn localized(&self, _key: &str) -> Option<String> {
        None
    }
    fn modifier_pressed(&self, _key: ModifierKey) -> bool {
        false
    }
    fn virtual_list_range(&self, _source: &str) -> Option<Range<usize>> {
        None
    }
    fn virtual_list_keys_validated(&self, _source: &str, _key_field: &str) -> bool {
        false
    }
    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult;
    fn foreach_row_heights(
        &self,
        source_id: &str,
        items: &[Value],
        selected_indices: &Arc<[usize]>,
        field: &str,
        revision: Option<u64>,
    ) -> Result<Arc<[u32]>, String> {
        let _ = (source_id, revision);
        compute_foreach_row_heights(items, selected_indices, field)
    }
    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        _source_id: &str,
        _collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
    ) -> Result<Arc<[usize]>, String> {
        compute_tree_visible_indices(
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
        .map(Arc::<[usize]>::from)
    }
}

pub(super) struct ActionStateOverlay<'a> {
    pub(super) base: &'a HashMap<String, Value>,
    pub(super) updates: &'a HashMap<String, Value>,
    pub(super) spacing: crate::theme::SpacingTokens,
    pub(super) modifiers: crate::event::KeyModifiers,
}

impl StateLookup for ActionStateOverlay<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self.updates, name).or_else(|| map_value_path(self.base, name))
    }

    fn spacing(&self, token: SpacingToken) -> f64 {
        token.value(self.spacing)
    }

    fn modifier_pressed(&self, key: ModifierKey) -> bool {
        match key {
            ModifierKey::Shift => self.modifiers.shift,
            ModifierKey::Control => self.modifiers.control,
            ModifierKey::Alt => self.modifiers.alt,
            ModifierKey::Super => self.modifiers.super_key,
        }
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }
}

pub(super) fn locale_is_right_to_left(locale: &str) -> bool {
    let language = locale
        .split(['-', '_'])
        .next()
        .unwrap_or(locale)
        .to_ascii_lowercase();
    matches!(
        language.as_str(),
        "ar" | "arc" | "dv" | "fa" | "he" | "ku" | "nqo" | "ps" | "sd" | "ug" | "ur" | "yi"
    )
}

pub(super) struct RuntimeLookup<'a> {
    pub(super) states: &'a HashMap<String, Value>,
    pub(super) materials: &'a HashMap<String, MaterialSpec>,
    pub(super) viewport_width: u32,
    pub(super) viewport_height: u32,
    pub(super) spacing: crate::theme::SpacingTokens,
    pub(super) translations: &'a HashMap<String, HashMap<String, String>>,
    pub(super) translation_locale_binding: Option<&'a str>,
    pub(super) translation_fallback_locale: Option<&'a str>,
    pub(super) virtual_list_ranges: &'a HashMap<String, Range<usize>>,
    pub(super) binding_generations: &'a HashMap<String, u64>,
    pub(super) validated_virtual_list_generations: &'a HashMap<(String, String), u64>,
    pub(super) tree_visibility_cache: &'a TreeVisibilityCache,
    pub(super) foreach_selection_cache: &'a ForEachSelectionCache,
    pub(super) foreach_row_height_cache: &'a ForEachRowHeightCache,
    pub(super) virtual_list_source_indices: &'a HashMap<String, usize>,
    pub(super) virtual_list_range_cursors: RefCell<HashMap<String, usize>>,
}

impl StateLookup for RuntimeLookup<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self.states, name)
    }
    fn spacing(&self, token: SpacingToken) -> f64 {
        token.value(self.spacing)
    }
    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.materials.get(name)
    }
    fn viewport_width(&self) -> Option<u32> {
        Some(self.viewport_width)
    }
    fn viewport_height(&self) -> Option<u32> {
        Some(self.viewport_height)
    }
    fn localized(&self, key: &str) -> Option<String> {
        let locale_binding = self.translation_locale_binding?;
        let locale = match self.states.get(locale_binding)? {
            Value::String(locale) => locale,
            _ => return None,
        };
        self.translations
            .get(locale)
            .and_then(|entries| entries.get(key))
            .or_else(|| {
                self.translation_fallback_locale
                    .and_then(|fallback| self.translations.get(fallback))
                    .and_then(|entries| entries.get(key))
            })
            .cloned()
    }
    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        let index = *self.virtual_list_source_indices.get(source)?;
        let ordinal = {
            let mut cursors = self.virtual_list_range_cursors.borrow_mut();
            let cursor = cursors.entry(source.to_owned()).or_default();
            let ordinal = *cursor;
            *cursor = cursor.saturating_add(1);
            ordinal
        };
        self.virtual_list_ranges
            .get(&virtual_list_source_id(index, ordinal))
            .cloned()
            .or_else(|| {
                self.virtual_list_ranges
                    .get(&virtual_list_source_id(index, 0))
                    .cloned()
            })
            .or_else(|| {
                (ordinal == 0)
                    .then(|| self.virtual_list_ranges.get(source).cloned())
                    .flatten()
            })
    }
    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        let generation = self
            .binding_generations
            .get(source)
            .copied()
            .unwrap_or_default();
        self.validated_virtual_list_generations
            .get(&(source.to_owned(), key_field.to_owned()))
            == Some(&generation)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        let generations = foreach_selection_dependencies(spec)
            .into_iter()
            .map(|name| {
                let generation = self
                    .binding_generations
                    .get(&name)
                    .copied()
                    .unwrap_or_default();
                (name, generation)
            })
            .collect::<Vec<_>>();
        if let Some((cached_generations, result)) =
            self.foreach_selection_cache.borrow().get(spec.source_id)
            && *cached_generations == generations
        {
            return result.clone();
        }
        let result = compute_foreach_selection(self, items, spec);
        self.foreach_selection_cache
            .borrow_mut()
            .insert(spec.source_id.to_owned(), (generations, result.clone()));
        result
    }

    fn foreach_row_heights(
        &self,
        source_id: &str,
        items: &[Value],
        selected_indices: &Arc<[usize]>,
        field: &str,
        revision: Option<u64>,
    ) -> Result<Arc<[u32]>, String> {
        let Some(revision) = revision else {
            return compute_foreach_row_heights(items, selected_indices, field);
        };
        if let Some((cached_indices, cached_field, cached_revision, heights)) =
            self.foreach_row_height_cache.borrow().get(source_id)
            && Arc::ptr_eq(cached_indices, selected_indices)
            && cached_field == field
            && *cached_revision == revision
        {
            return heights.clone();
        }
        let heights = compute_foreach_row_heights(items, selected_indices, field);
        self.foreach_row_height_cache.borrow_mut().insert(
            source_id.to_owned(),
            (
                Arc::clone(selected_indices),
                field.to_owned(),
                revision,
                heights.clone(),
            ),
        );
        heights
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
    ) -> Result<Arc<[usize]>, String> {
        let generation = self
            .binding_generations
            .get(collection)
            .copied()
            .unwrap_or_default();
        let mut cache = self.tree_visibility_cache.borrow_mut();
        if let Some((cached_generation, cached_result)) = cache.get(source_id)
            && *cached_generation == generation
        {
            return cached_result.clone();
        }
        let result = compute_tree_visible_indices(
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
        .map(Arc::<[usize]>::from);
        cache.insert(source_id.to_owned(), (generation, result.clone()));
        result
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

pub(super) struct ScopedState<'a, 'slot> {
    parent: &'a dyn StateLookup,
    local: HashMap<String, Value>,
    pub(super) slot: Option<(&'slot Widget, &'a dyn StateLookup)>,
}

impl<'a, 'slot> ScopedState<'a, 'slot> {
    pub(super) fn new(parent: &'a dyn StateLookup) -> Self {
        Self {
            parent,
            local: HashMap::new(),
            slot: None,
        }
    }

    pub(super) fn insert(&mut self, name: &str, value: Value) {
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

    fn spacing(&self, token: SpacingToken) -> f64 {
        self.parent.spacing(token)
    }

    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.parent.material(name)
    }

    fn viewport_width(&self) -> Option<u32> {
        self.parent.viewport_width()
    }

    fn viewport_height(&self) -> Option<u32> {
        self.parent.viewport_height()
    }

    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        self.slot.or_else(|| self.parent.slot_binding())
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        self.parent.virtual_list_range(source)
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
        )
    }
}

/// A row-local lookup that borrows its record instead of copying the record
/// and every field into a temporary map for each `ForEach`/`VirtualList` row.
pub(super) struct RecordScope<'a, S: StateLookup + ?Sized = dyn StateLookup> {
    parent: &'a S,
    item_name: &'a str,
    item: &'a Value,
}

impl<'a, S: StateLookup + ?Sized> RecordScope<'a, S> {
    pub(super) fn new(parent: &'a S, item_name: &'a str, item: &'a Value) -> Self {
        Self {
            parent,
            item_name,
            item,
        }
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

    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.parent.material(name)
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        self.parent.virtual_list_range(source)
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
        )
    }
}
