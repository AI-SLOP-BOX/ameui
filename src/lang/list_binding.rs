use super::*;

#[derive(Clone, Copy)]
pub(crate) struct ForEachSelectionSpec<'a> {
    pub(crate) source_id: &'a str,
    pub(crate) collection: &'a str,
    pub(crate) item_name: &'a str,
    pub(crate) key_field: &'a str,
    pub(crate) filter: Option<&'a Expr>,
    pub(crate) sort_by: Option<&'a str>,
    pub(crate) sort_descending: bool,
    pub(crate) validate_keys: bool,
}

pub(crate) trait StateLookup {
    fn get(&self, name: &str) -> Option<&Value>;
    /// Records a non-fatal lowering diagnostic for the host to inspect
    /// (e.g. via `AmeRuntime::take_lowering_notes`). Default no-op.
    fn note(&self, _message: &str) {}
    /// True when `.ame` declared the binding with `= lazy`; the host wires
    /// windowed slices into the runtime so lowering can proceed with an
    /// empty placeholder list instead of erroring.
    fn is_lazy_binding(&self, _name: &str) -> bool {
        false
    }
    /// Returns the last known-good effective option id previously remembered
    /// for this binding (lowering writes it via `remember_select`).
    fn last_valid_select(&self, _binding: &str) -> Option<String> {
        None
    }
    /// Remember an option id so future builds with an unmatched binding can
    /// fall back to the previously valid choice instead of losing the view.
    fn remember_select(&self, _binding: &str, _id: &str) {}
    fn material(&self, _name: &str) -> Option<&MaterialSpec> {
        None
    }
    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        None
    }
    fn localized(&self, _key: &str) -> Option<String> {
        None
    }
    /// Selects the plural branch for `count` when the catalog defines one;
    /// plain entries return the same template for every count.
    fn localized_plural(&self, key: &str, _count: f64) -> Option<String> {
        self.localized(key)
    }
    fn modifier_pressed(&self, _key: ModifierKey) -> bool {
        false
    }
    /// Generation stamp of a binding (REQ-231 memo dependency tracking).
    fn binding_generation(&self, _name: &str) -> Option<u64> {
        None
    }
    /// Memoized subtree for a component call with these args and binding
    /// generations (REQ-231). `None` when the memo is unavailable.
    fn component_memo_lookup(
        &self,
        _key: &crate::lang::ComponentMemoKey,
    ) -> Option<Arc<crate::view::ViewNode>> {
        None
    }
    fn component_memo_store(
        &self,
        _key: crate::lang::ComponentMemoKey,
        _node: Arc<crate::view::ViewNode>,
    ) {
    }
    /// Static set of binding names the component body may read.
    fn component_dependencies(&self, _component: &str) -> Arc<BTreeSet<String>> {
        Arc::new(BTreeSet::new())
    }
    /// Allocate (and return) the `ame-vl-{index}-{ordinal}` source ID for the
    /// Nth lowering of `source`, alongside the range for that allocation.
    /// Each call consumes the shared ordinal cursor exactly once, so the ID
    /// stamped on the lowered node matches the range consumed at lowering
    /// time regardless of which branches are active in the final build.
    fn virtual_list_range_with_id(&self, _source: &str) -> Option<(String, Option<Range<usize>>)> {
        None
    }
    fn virtual_list_total(&self, _source: &str) -> Option<usize> {
        None
    }
    fn virtual_list_window_start(&self, _source: &str) -> Option<usize> {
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
        filter: Option<&Expr>,
        sort_by: Option<&str>,
        sort_descending: bool,
    ) -> Result<Arc<[usize]>, String> {
        if filter.is_none() {
            let empty: HashMap<String, Value> = HashMap::new();
            return compute_tree_visible_indices(
                &empty,
                items,
                key_field,
                depth_field,
                label_field,
                has_children_field,
                expanded_field,
                selected_field,
                None,
                sort_by,
                sort_descending,
            )
            .map(Arc::<[usize]>::from);
        }
        Err("tree `where` requires a states-aware lookup implementation".to_owned())
    }
}

pub(crate) struct ActionStateOverlay<'a> {
    pub(crate) base: &'a HashMap<String, Value>,
    pub(crate) updates: &'a HashMap<String, Value>,
    pub(crate) locals: &'a HashMap<String, Value>,
    pub(crate) modifiers: crate::event::KeyModifiers,
}

impl StateLookup for ActionStateOverlay<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self.locals, name)
            .or_else(|| map_value_path(self.updates, name))
            .or_else(|| map_value_path(self.base, name))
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

pub(crate) struct RuntimeLookup<'a> {
    pub(crate) states: &'a HashMap<String, Value>,
    pub(crate) translations: &'a HashMap<String, HashMap<String, super::TranslationEntry>>,
    pub(crate) translation_locale_binding: Option<&'a str>,
    pub(crate) translation_literal_locale: Option<&'a str>,
    pub(crate) translation_fallback_locale: Option<&'a str>,
    pub(crate) materials: &'a HashMap<String, MaterialSpec>,
    pub(crate) virtual_list_ranges: &'a HashMap<String, Range<usize>>,
    pub(crate) virtual_list_totals: &'a HashMap<String, usize>,
    pub(crate) virtual_list_window_starts: &'a HashMap<String, usize>,
    pub(crate) binding_generations: &'a HashMap<String, u64>,
    pub(crate) validated_virtual_list_generations: &'a HashMap<(String, String), u64>,
    pub(crate) tree_visibility_cache: &'a TreeVisibilityCache,
    pub(crate) foreach_selection_cache: &'a ForEachSelectionCache,
    pub(crate) virtual_list_source_indices: &'a HashMap<String, usize>,
    pub(crate) virtual_list_range_cursors: RefCell<HashMap<String, usize>>,
    pub(crate) reads: RefCell<HashSet<String>>,
    pub(crate) notes: &'a RefCell<Vec<String>>,
    pub(crate) last_valid_select_ids: &'a RefCell<HashMap<String, String>>,
    pub(crate) lazy_bindings: &'a HashSet<String>,
    pub(crate) component_memo: &'a ComponentMemoCache,
    pub(crate) component_dependency_scans: &'a ComponentDependencyScanCache,
    pub(crate) component_memo_hits: &'a std::cell::Cell<u64>,
    pub(crate) component_memo_misses: &'a std::cell::Cell<u64>,
    pub(crate) components: &'a HashMap<String, crate::lang::Component>,
}

/// A row-local lookup that borrows its record instead of copying the record
/// and every field into a temporary map for each `ForEach`/`VirtualList` row.
pub(crate) struct RecordScope<'a, S: StateLookup + ?Sized = dyn StateLookup> {
    pub(crate) parent: &'a S,
    pub(crate) item_name: &'a str,
    pub(crate) item: &'a Value,
}

impl<'a, S: StateLookup + ?Sized> RecordScope<'a, S> {
    pub(crate) fn new(parent: &'a S, item_name: &'a str, item: &'a Value) -> Self {
        Self {
            parent,
            item_name,
            item,
        }
    }
}

mod part01;
pub use part01::*;
mod part02;
pub use part02::*;
