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

impl<'a> RuntimeLookup<'a> {
    /// Collect every binding read by `name` and, recursively, by any
    /// component it calls (REQ-399). `visiting` breaks component call cycles.
    fn collect_component_reads(
        &self,
        name: &str,
        reads: &mut BTreeSet<String>,
        visiting: &mut BTreeSet<String>,
    ) {
        if !visiting.insert(name.to_owned()) {
            return;
        }
        if let Some(component_def) = self.components.get(name) {
            collect_binding_reads(&component_def.body, reads);
            // Walk the body for nested ComponentCall nodes; their arguments'
            // bindings were already captured by collect_binding_reads' Debug
            // scan, but their bodies are separate component definitions.
            let mut stack = vec![&component_def.body];
            while let Some(widget) = stack.pop() {
                if let super::Widget::ComponentCall { name: child, .. } = widget {
                    self.collect_component_reads(child, reads, visiting);
                }
                for child in parser::validation_children(widget) {
                    stack.push(child);
                }
            }
        }
        visiting.remove(name);
    }

    fn locale_tag(&self) -> Option<String> {
        let locale_binding = self.translation_locale_binding?;
        self.reads.borrow_mut().insert(locale_binding.to_owned());
        match self.states.get(locale_binding)? {
            Value::String(locale) => Some(locale.clone()),
            _ => None,
        }
    }

    fn translation_entry(&self, key: &str) -> Option<&super::TranslationEntry> {
        let locale_binding = self.translation_locale_binding?;
        self.reads.borrow_mut().insert(locale_binding.to_owned());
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
    }
}

impl StateLookup for RuntimeLookup<'_> {
    fn note(&self, message: &str) {
        self.notes.borrow_mut().push(message.to_owned());
    }
    fn is_lazy_binding(&self, name: &str) -> bool {
        self.lazy_bindings.contains(name)
    }
    fn last_valid_select(&self, binding: &str) -> Option<String> {
        self.last_valid_select_ids.borrow().get(binding).cloned()
    }
    fn remember_select(&self, binding: &str, id: &str) {
        self.last_valid_select_ids
            .borrow_mut()
            .insert(binding.to_owned(), id.to_owned());
    }
    fn get(&self, name: &str) -> Option<&Value> {
        self.reads.borrow_mut().insert(name.to_owned());
        map_value_path(self.states, name)
    }

    fn binding_generation(&self, name: &str) -> Option<u64> {
        self.binding_generations.get(name).copied()
    }

    fn component_memo_lookup(
        &self,
        key: &crate::lang::ComponentMemoKey,
    ) -> Option<Arc<crate::view::ViewNode>> {
        let cached = self.component_memo.borrow().get(key).cloned();
        if cached.is_some() {
            self.component_memo_hits
                .set(self.component_memo_hits.get() + 1);
        } else {
            self.component_memo_misses
                .set(self.component_memo_misses.get() + 1);
        }
        cached
    }

    fn component_memo_store(
        &self,
        key: crate::lang::ComponentMemoKey,
        node: Arc<crate::view::ViewNode>,
    ) {
        const CAPACITY: usize = 512;
        let mut cache = self.component_memo.borrow_mut();
        // At capacity, keep everything that already proved reusable instead
        // of evicting — hits stay warm for the working set.
        if cache.len() >= CAPACITY && !cache.contains_key(&key) {
            return;
        }
        cache.insert(key, node);
    }

    fn component_dependencies(&self, component: &str) -> Arc<BTreeSet<String>> {
        if let Some(cached) = self.component_dependency_scans.borrow().get(component) {
            return Arc::clone(cached);
        }
        let mut reads = BTreeSet::new();
        let mut visiting = BTreeSet::new();
        self.collect_component_reads(component, &mut reads, &mut visiting);
        let reads = Arc::new(reads);
        let mut cache = self.component_dependency_scans.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(component.to_owned(), Arc::clone(&reads));
        reads
    }
    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.materials.get(name)
    }
    fn localized(&self, key: &str) -> Option<String> {
        self.translation_entry(key)
            .map(|entry| entry.fallback_template().to_owned())
    }

    fn localized_plural(&self, key: &str, count: f64) -> Option<String> {
        let locale = self.locale_tag()?;
        self.translation_entry(key)
            .map(|entry| entry.for_count(&locale, count).to_owned())
    }
    fn virtual_list_range_with_id(&self, source: &str) -> Option<(String, Option<Range<usize>>)> {
        let index = *self.virtual_list_source_indices.get(source)?;
        let ordinal = {
            let mut cursors = self.virtual_list_range_cursors.borrow_mut();
            let cursor = cursors.entry(source.to_owned()).or_default();
            let ordinal = *cursor;
            *cursor = cursor.saturating_add(1);
            ordinal
        };
        let id = virtual_list_source_id(index, ordinal);
        let range = self.virtual_list_ranges.get(&id).cloned().or_else(|| {
            (ordinal == 0)
                .then(|| self.virtual_list_ranges.get(source).cloned())
                .flatten()
        });
        Some((id, range))
    }
    fn virtual_list_total(&self, source: &str) -> Option<usize> {
        self.virtual_list_totals.get(source).copied()
    }
    fn virtual_list_window_start(&self, source: &str) -> Option<usize> {
        self.virtual_list_window_starts.get(source).copied()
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
        let dependency_generations = |names: BTreeSet<String>| {
            names
                .into_iter()
                .map(|name| {
                    let generation = self
                        .binding_generations
                        .get(&name)
                        .copied()
                        .unwrap_or_default();
                    (name, generation)
                })
                .collect::<Vec<_>>()
        };
        let generations =
            dependency_generations(tree_visibility_dependencies(collection, filter, "row"));
        let mut cache = self.tree_visibility_cache.borrow_mut();
        if let Some((cached_generations, cached_result)) = cache.get(source_id)
            && *cached_generations == generations
        {
            return cached_result.clone();
        }
        let result = compute_tree_visible_indices(
            self,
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
        .map(Arc::<[usize]>::from);
        cache.insert(source_id.to_owned(), (generations, result.clone()));
        result
    }
}

pub(crate) fn foreach_selection_dependencies(spec: ForEachSelectionSpec<'_>) -> BTreeSet<String> {
    let mut dependencies = BTreeSet::new();
    if let Some(filter) = spec.filter {
        collect_expression_variables(filter, &mut dependencies);
    }
    dependencies.retain(|name| {
        name != spec.item_name
            && !name
                .strip_prefix(spec.item_name)
                .is_some_and(|suffix| suffix.starts_with('.'))
    });
    dependencies.insert(spec.collection.to_owned());
    dependencies
}

pub(crate) fn collect_expression_variables(expression: &Expr, output: &mut BTreeSet<String>) {
    match expression {
        Expr::Variable(name) => {
            output.insert(name.clone());
        }
        Expr::Modifier(_) => {}
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => collect_expression_variables(value, output),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => {
            collect_expression_variables(left, output);
            collect_expression_variables(right, output);
        }
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            collect_expression_variables(condition, output);
            collect_expression_variables(when_true, output);
            collect_expression_variables(when_false, output);
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) => {}
    }
}

pub(crate) fn tree_visibility_dependencies(
    collection: &str,
    filter: Option<&Expr>,
    item_name: &str,
) -> BTreeSet<String> {
    foreach_selection_dependencies(ForEachSelectionSpec {
        source_id: "",
        collection,
        item_name,
        key_field: "",
        filter,
        sort_by: None,
        sort_descending: false,
        validate_keys: false,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_tree_visible_indices(
    states: &dyn StateLookup,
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
) -> Result<Vec<usize>, String> {
    const MAX_TREE_ROWS: usize = 1_000_000;
    if items.len() > MAX_TREE_ROWS {
        return Err(format!(
            "Tree source exceeds the {} row safety limit",
            MAX_TREE_ROWS
        ));
    }
    let depth_of = |item: &Value| -> Result<usize, String> {
        let Value::Record(fields) = item else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let Value::Int(depth) = fields
            .get(depth_field)
            .ok_or_else(|| format!("Tree row is missing depth field `{depth_field}`"))?
        else {
            return Err(format!("Tree depth field `{depth_field}` must be Int"));
        };
        if !(0..=64).contains(depth) {
            return Err("Tree row depth must be between 0 and 64".to_owned());
        }
        Ok(*depth as usize)
    };
    // Pass 1 — validate every row and remember the structural fields the
    // later passes need; every declared field is checked regardless of the
    // filter so bad records fail the build exactly as before.
    let mut depths = Vec::with_capacity(items.len());
    let mut expanded_flags = Vec::with_capacity(items.len());
    let mut has_children_flags = Vec::with_capacity(items.len());
    let mut seen_keys = HashSet::with_capacity(items.len());
    for item in items.iter() {
        let Value::Record(fields) = item else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let key_value = fields
            .get(key_field)
            .ok_or_else(|| format!("Tree row is missing key field `{key_field}`"))?;
        let key = match key_value {
            Value::String(value) => StableKey::from(value.clone()),
            Value::Int(value) => StableKey::from(*value),
            _ => return Err("ForEach keys must be String or Int record fields".to_owned()),
        };
        if !seen_keys.insert(key.clone()) {
            return Err(format!("Tree contains duplicate key `{key:?}`"));
        }
        depths.push(depth_of(item)?);

        let Value::String(label) = fields
            .get(label_field)
            .ok_or_else(|| format!("Tree row is missing label field `{label_field}`"))?
        else {
            return Err(format!("Tree label field `{label_field}` must be String"));
        };
        if label.is_empty() || label.chars().count() > 1024 {
            return Err("Tree labels must contain 1–1024 characters".to_owned());
        }
        let read_bool = |field: &str| -> Result<bool, String> {
            match fields.get(field) {
                Some(Value::Bool(value)) => Ok(*value),
                Some(_) => Err(format!("Tree field `{field}` must be Bool")),
                None => Err(format!("Tree row is missing field `{field}`")),
            }
        };
        let has_children = read_bool(has_children_field)?;
        let expanded = read_bool(expanded_field)?;
        has_children_flags.push(has_children);
        expanded_flags.push(expanded);
        let _selected = read_bool(selected_field)?;
    }
    // Pass 2 — filter. A row survives when it matches the predicate or when
    // a descendant of it does, so surviving parents carry their filtered
    // children with them (preorder structure is preserved).
    let mut keep = vec![false; items.len()];
    if let Some(filter) = filter {
        for (index, item) in items.iter().enumerate() {
            let row_states = RecordScope::new(states, "row", item);
            match evaluate(filter, &row_states)? {
                Value::Bool(value) => keep[index] = value,
                _ => {
                    return Err("Tree where condition must evaluate to Bool".to_owned());
                }
            }
        }
        let mut stack: Vec<usize> = Vec::new();
        for index in (0..items.len()).rev() {
            while let Some(&top) = stack.last() {
                if depths[top] <= depths[index] {
                    stack.pop();
                } else {
                    break;
                }
            }
            if keep[index] || !stack.is_empty() {
                keep[index] = true;
                stack.push(index);
            }
        }
    } else {
        keep.fill(true);
    }
    let kept: Vec<usize> = (0..items.len()).filter(|&index| keep[index]).collect();
    // Pass 3 — sort siblings. Children always follow their (sorted) parent,
    // so the preorder shape — and the depth interpretation the visibility
    // pass relies on — is preserved.
    let order = match sort_by {
        Some(sort_field) => {
            sort_tree_siblings(items, &kept, &depth_of, sort_field, sort_descending)?
        }
        None => kept,
    };
    // Pass 4 — visibility: hide everything under a collapsed parent.
    let mut visible = Vec::with_capacity(order.len().min(4096));
    let mut collapsed_depth: Option<usize> = None;
    for index in order {
        let depth = depths[index];
        if collapsed_depth.is_some_and(|collapsed| depth > collapsed) {
            continue;
        }
        collapsed_depth = None;
        if has_children_flags[index] && !expanded_flags[index] {
            collapsed_depth = Some(depth);
        }
        visible.push(index);
    }
    Ok(visible)
}

/// Stable sibling-group sort: splits a preorder slice of row indices into
/// maximal sibling groups (a row and the deeper rows that follow it),
/// sorts each group by `sort_field`, and recurses into the children.
fn sort_tree_siblings(
    items: &[Value],
    rows: &[usize],
    depth_of: &dyn Fn(&Value) -> Result<usize, String>,
    sort_field: &str,
    sort_descending: bool,
) -> Result<Vec<usize>, String> {
    if rows.len() <= 1 {
        return Ok(rows.to_vec());
    }
    let depth = |position: usize| -> Result<usize, String> { depth_of(&items[rows[position]]) };
    let min_depth = rows
        .iter()
        .map(|&row| depth_of(&items[row]))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .min()
        .unwrap_or(0);
    // Split the slice into sibling groups at the shallowest depth.
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if depth(i)? == min_depth {
            let mut j = i + 1;
            while j < rows.len() && depth(j)? > min_depth {
                j += 1;
            }
            groups.push((i, j));
            i = j;
        } else {
            // Defensive: a shallower-than-min row cannot occur after the
            // min computation; treat it as a singleton group.
            groups.push((i, i + 1));
            i += 1;
        }
    }
    // Sort sibling groups stably by the requested scalar key.
    let key_of = |position: usize| -> Result<&Value, String> {
        let Value::Record(fields) = &items[rows[position]] else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let key = fields
            .get(sort_field)
            .ok_or_else(|| format!("Tree sort field `{sort_field}` is missing from an item"))?;
        if !matches!(
            key,
            Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::String(_)
        ) {
            return Err(format!("Tree sort field `{sort_field}` must be scalar"));
        }
        Ok(key)
    };
    let mut keyed: Vec<((usize, usize), &Value)> = Vec::with_capacity(groups.len());
    for &(start, end) in &groups {
        keyed.push(((start, end), key_of(start)?));
    }
    keyed.sort_by(|(_, left), (_, right)| {
        let order = match (left, right) {
            (Value::Int(left), Value::Int(right)) => left.cmp(right),
            (Value::Float(left), Value::Float(right)) => left.total_cmp(right),
            (Value::Bool(left), Value::Bool(right)) => left.cmp(right),
            (Value::String(left), Value::String(right)) => left.cmp(right),
            _ => std::cmp::Ordering::Equal,
        };
        if sort_descending {
            order.reverse()
        } else {
            order
        }
    });
    let mut out = Vec::with_capacity(rows.len());
    for ((start, end), _) in keyed {
        out.push(rows[start]);
        out.extend(sort_tree_siblings(
            items,
            &rows[start + 1..end],
            depth_of,
            sort_field,
            sort_descending,
        )?);
    }
    Ok(out)
}

pub(crate) fn compute_foreach_selection(
    states: &dyn StateLookup,
    items: &[Value],
    spec: ForEachSelectionSpec<'_>,
) -> ForEachSelectionResult {
    let mut selected: Vec<(usize, Option<&Value>)> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        if !matches!(item, Value::Record(_)) {
            return Err(format!(
                "ForEach source `{}` contains a non-record item",
                spec.collection
            ));
        }
        let row_states = RecordScope::new(states, spec.item_name, item);
        if let Some(filter) = spec.filter {
            match evaluate(filter, &row_states)? {
                Value::Bool(true) => {}
                Value::Bool(false) => continue,
                _ => return Err("ForEach where condition must evaluate to Bool".to_owned()),
            }
        }
        let sort_key = if let Some(sort_field) = spec.sort_by {
            let Value::Record(fields) = item else {
                return Err(format!(
                    "ForEach source `{}` contains a non-record item",
                    spec.collection
                ));
            };
            let sort_key = fields.get(sort_field).ok_or_else(|| {
                format!("ForEach sort field `{sort_field}` is missing from an item")
            })?;
            if !matches!(
                sort_key,
                Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::String(_)
            ) {
                return Err(format!("ForEach sort field `{sort_field}` must be scalar"));
            }
            Some(sort_key)
        } else {
            None
        };
        selected.push((index, sort_key));
    }
    if spec.sort_by.is_some() {
        selected.sort_by(|(_, left), (_, right)| {
            let order = match (left, right) {
                (Some(Value::Int(left)), Some(Value::Int(right))) => left.cmp(right),
                (Some(Value::Float(left)), Some(Value::Float(right))) => left.total_cmp(right),
                (Some(Value::Bool(left)), Some(Value::Bool(right))) => left.cmp(right),
                (Some(Value::String(left)), Some(Value::String(right))) => left.cmp(right),
                _ => std::cmp::Ordering::Equal,
            };
            if spec.sort_descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    if spec.validate_keys {
        let mut seen = HashSet::with_capacity(selected.len().min(4096));
        for (index, _) in &selected {
            let Value::Record(fields) = &items[*index] else {
                return Err("ForEach source contains a non-record item".to_owned());
            };
            let key = match fields.get(spec.key_field) {
                Some(Value::String(value)) => StableKey::from(value.clone()),
                Some(Value::Int(value)) => StableKey::from(*value),
                Some(_) => {
                    return Err(format!(
                        "ForEach key `{}` must be String or Int",
                        spec.key_field
                    ));
                }
                None => {
                    return Err(format!(
                        "ForEach key field `{}` is missing from an item",
                        spec.key_field
                    ));
                }
            };
            if !seen.insert(key.clone()) {
                return Err(format!("ForEach contains duplicate key `{key:?}`"));
            }
        }
    }
    Ok(selected
        .into_iter()
        .map(|(index, _)| index)
        .collect::<Vec<_>>()
        .into())
}

pub(crate) fn virtual_list_source_id(source_index: usize, ordinal: usize) -> String {
    format!("ame-vl-{source_index}-{ordinal}")
}

pub(crate) enum ListBindingValidationError {
    TypeMismatch,
    Key(String),
}

/// Validates a single record against a record schema without touching the
/// surrounding list, used by `apply_list_patch` to reject bad edits before
/// any state is mutated. Field-level shape mismatch returns a string safe to
/// embed in a diagnostic; key-field uniqueness is validated by the caller on
/// the fully patched list.
pub(crate) fn validate_patch_record(
    record: &Value,
    record_fields: &HashMap<String, AmeType>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> Result<(), String> {
    let Value::Record(values) = record else {
        return Err("patch record is not a record".to_owned());
    };
    if values.len() != record_fields.len() {
        return Err(format!(
            "patch record has {} fields, expected {}",
            values.len(),
            record_fields.len()
        ));
    }
    for (name, ty) in record_fields {
        match values.get(name) {
            Some(value) if value_matches_type(ty, None, value, records, enum_variants) => {}
            Some(_) => {
                return Err(format!("patch record field `{name}` has a mismatched type"));
            }
            None => return Err(format!("patch record field `{name}` is missing")),
        }
    }
    Ok(())
}

pub(crate) fn validate_list_record_binding(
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
    for item in items {
        let Value::Record(values) = item else {
            return Err(ListBindingValidationError::TypeMismatch);
        };
        if values.len() != record_fields.len()
            || record_fields.iter().any(|(name, ty)| {
                values.get(name).is_none_or(|value| {
                    !value_matches_type(ty, None, value, records, enum_variants)
                })
            })
        {
            return Err(ListBindingValidationError::TypeMismatch);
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

pub(crate) fn validate_virtual_list_keys(items: &[Value], key_field: &str) -> Result<(), String> {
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

pub(crate) fn collect_virtual_list_key_fields(
    widget: &Widget,
    output: &mut HashMap<String, Vec<String>>,
) {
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
pub(crate) fn collect_toast_proposals(
    widget: &Widget,
    output: &mut HashMap<String, ActionToastBinding>,
) {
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
pub(crate) struct ActionToastBinding {
    pub on_success: Option<String>,
    pub on_failure: Option<String>,
    pub priority: crate::notification::ToastPriority,
    pub retry_action: Option<String>,
    pub cancel_action: Option<String>,
}

fn find_innermost_button_action(widget: &Widget) -> Option<String> {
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

pub(crate) fn collect_select_option_ids(
    widget: &Widget,
    output: &mut HashMap<String, Vec<String>>,
) {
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

pub(crate) fn collect_virtual_tree_sources(widget: &Widget, output: &mut Vec<String>) {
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
pub(crate) fn collect_binding_reads(widget: &Widget, output: &mut BTreeSet<String>) {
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

fn collect_template_reads(template: &str, output: &mut BTreeSet<String>) {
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

fn collect_binding_walk(widget: &Widget, output: &mut BTreeSet<String>) {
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

pub(crate) struct ScopedState<'a, 'slot> {
    pub(crate) parent: &'a dyn StateLookup,
    pub(crate) local: HashMap<String, Value>,
    pub(crate) slot: Option<(&'slot Widget, &'a dyn StateLookup)>,
}

impl<'a, 'slot> ScopedState<'a, 'slot> {
    pub(crate) fn new(parent: &'a dyn StateLookup) -> Self {
        Self {
            parent,
            local: HashMap::new(),
            slot: None,
        }
    }

    pub(crate) fn insert(&mut self, name: &str, value: Value) {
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
