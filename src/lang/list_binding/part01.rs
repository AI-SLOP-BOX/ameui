pub use super::*;

impl<'a> RuntimeLookup<'a> {
    /// Collect every binding read by `name` and, recursively, by any
    /// component it calls (REQ-399). `visiting` breaks component call cycles.
    pub fn collect_component_reads(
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

    /// Whether `component` (or any nested component it calls) contains a
    /// `{t.key}` localization placeholder (REQ-423).
    pub fn component_uses_translations(&self, name: &str) -> bool {
        fn body_uses(widget: &super::Widget) -> bool {
            crate::lang::parser::validation::widget_templates(widget)
                .iter()
                .any(|template| {
                    !crate::lang::parser::validation::localization_references(template).is_empty()
                })
        }
        let Some(component_def) = self.components.get(name) else {
            return false;
        };
        let mut stack = vec![&component_def.body];
        let mut visiting = BTreeSet::new();
        while let Some(widget) = stack.pop() {
            if body_uses(widget) {
                return true;
            }
            if let super::Widget::ComponentCall { name: child, .. } = widget
                && visiting.insert(child.as_str())
            {
                if let Some(def) = self.components.get(child) {
                    stack.push(&def.body);
                }
            }
            for child in parser::validation_children(widget) {
                stack.push(child);
            }
        }
        false
    }

    pub fn locale_tag(&self) -> Option<String> {
        if let Some(locale_binding) = self.translation_locale_binding {
            self.reads.borrow_mut().insert(locale_binding.to_owned());
            return match self.states.get(locale_binding)? {
                Value::String(locale) => Some(locale.clone()),
                _ => None,
            };
        }
        self.translation_literal_locale.map(str::to_owned)
    }

    pub fn translation_entry(&self, key: &str) -> Option<&super::TranslationEntry> {
        self.translation_entry_with_locale(key).map(|(entry, _)| entry)
    }

    pub fn translation_entry_with_locale(
        &self,
        key: &str,
    ) -> Option<(&super::TranslationEntry, &str)> {
        let locale: &str = if let Some(locale_binding) = self.translation_locale_binding {
            self.reads.borrow_mut().insert(locale_binding.to_owned());
            match self.states.get(locale_binding)? {
                Value::String(locale) => locale.as_str(),
                _ => return None,
            }
        } else if let Some(literal) = self.translation_literal_locale {
            literal
        } else {
            return None;
        };
        self.translations
            .get(locale)
            .and_then(|entries| entries.get(key))
            .map(|entry| (entry, locale))
            .or_else(|| {
                self.translation_fallback_locale.and_then(|fallback| {
                    self.translations
                        .get(fallback)
                        .and_then(|entries| entries.get(key))
                        .map(|entry| (entry, fallback))
                })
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
        // REQ-423: `{t.key}` placeholders are intentionally not binding reads,
        // but their resolved text depends on the active locale binding. Without
        // this dependency a pure component memo survives a locale switch and
        // keeps replaying stale localized text.
        if let Some(locale) = self.translation_locale_binding
            && self.component_uses_translations(component)
        {
            reads.insert(locale.to_owned());
        }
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
        let _active = self.locale_tag()?;
        self.translation_entry_with_locale(key)
            .map(|(entry, source_locale)| entry.for_count(source_locale, count).to_owned())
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

pub fn foreach_selection_dependencies(spec: ForEachSelectionSpec<'_>) -> BTreeSet<String> {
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

pub fn collect_expression_variables(expression: &Expr, output: &mut BTreeSet<String>) {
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

pub fn tree_visibility_dependencies(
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
pub fn compute_tree_visible_indices(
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
pub fn sort_tree_siblings(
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

pub fn compute_foreach_selection(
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

pub fn virtual_list_source_id(source_index: usize, ordinal: usize) -> String {
    format!("ame-vl-{source_index}-{ordinal}")
}

pub enum ListBindingValidationError {
    TypeMismatch,
    FieldMismatch(String),
    Key(String),
}
