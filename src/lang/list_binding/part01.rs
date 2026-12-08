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

#[path = "selection_helpers.rs"]
mod selection_helpers;
pub use selection_helpers::*;
