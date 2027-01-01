use super::*;

// wasm32-unknown-unknown has no OS clock: `crate::wasm_time::Instant::now()` panics
// there. Tree lowering timestamps itself for profiling, so use the browser's
// monotonic clock instead (REQ-385 WebGPU present host).
#[cfg(not(target_arch = "wasm32"))]
use crate::wasm_time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

impl AmeRuntime {
    pub(crate) fn execute_action_statements(
        &self,
        statements: &[ActionStatement],
        modifiers: crate::event::KeyModifiers,
        updates: &mut HashMap<String, Value>,
        locals: &mut HashMap<String, Value>,
        local_types: &mut HashMap<String, AmeType>,
    ) -> Result<(), String> {
        for statement in statements {
            match statement {
                ActionStatement::Assignment(assignment) => {
                    let is_local = locals.contains_key(&assignment.name);
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let value = evaluate(&assignment.value, &state)?;
                    let expected_type = if is_local {
                        local_types.get(&assignment.name).copied()
                    } else {
                        self.state_types.get(&assignment.name).copied()
                    };
                    let value = expected_type
                        .map(|ty| optionalize(ty, value.clone()))
                        .unwrap_or(value);
                    if is_local {
                        locals.insert(assignment.name.clone(), value);
                        continue;
                    }
                    if let Some((root_name, path)) = assignment.name.split_once('.') {
                        let Some(mut root) = updates
                            .get(root_name)
                            .cloned()
                            .or_else(|| self.states.get(root_name).cloned())
                        else {
                            return Err(format!(
                                "nested state `{}` has no root record",
                                assignment.name
                            ));
                        };
                        if !set_value_at_path(&mut root, path, value) {
                            return Err(format!(
                                "nested state path `{}` is invalid",
                                assignment.name
                            ));
                        }
                        updates.insert(root_name.to_owned(), root);
                    } else {
                        updates.insert(assignment.name.clone(), value);
                    }
                }
                ActionStatement::LocalBinding { name, value, ty } => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let value = evaluate(value, &state)?;
                    locals.insert(name.clone(), value);
                    if let Some(ty) = ty {
                        local_types.insert(name.clone(), *ty);
                    }
                }
                ActionStatement::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let branch = match evaluate(condition, &state)? {
                        Value::Bool(true) => then_branch,
                        Value::Bool(false) => else_branch,
                        _ => return Err("if condition did not evaluate to Bool".to_owned()),
                    };
                    // Lexical scope for the branch: bindings created inside die
                    // at the branch boundary. Assignments to a local bound
                    // before the branch keep the outer binding alive.
                    let keys_before: std::collections::HashSet<String> =
                        locals.keys().cloned().collect();
                    self.execute_action_statements(
                        branch,
                        modifiers,
                        updates,
                        locals,
                        local_types,
                    )?;
                    locals.retain(|key, _| keys_before.contains(key));
                    local_types.retain(|key, _| keys_before.contains(key));
                }
            }
        }
        Ok(())
    }

    /// Dispatch a control event emitted by a text field or checkbox.
    pub fn invoke_action_with_value(
        &mut self,
        name: &str,
        value: ActionValue,
    ) -> Result<(), Diagnostic> {
        if !self.host_actions.contains(name) {
            return Err(self.diagnostic(1, 1, format!("unknown host action `{name}`")));
        }
        self.invoke_action_with_context(
            name,
            Some(value),
            None,
            crate::event::KeyModifiers::default(),
        )
    }

    pub fn view_tree(&self) -> Result<ViewTree, Diagnostic> {
        self.cached_view_tree_arc().map(|tree| (*tree).clone())
    }

    /// Returns the cached (or freshly built) view tree behind an `Arc`.
    /// Repeated calls while the tree is cached all hand back the same Arc,
    /// so hosts can inspect an immutable snapshot for free instead of deep
    /// cloning the tree per query. `view_tree` remains for owners that
    /// require an owned value. Exposing the Arc makes it impossible to
    /// accidentally materialize a second copy in tight host loops.
    pub fn view_tree_arc(&self) -> Result<Arc<ViewTree>, Diagnostic> {
        self.cached_view_tree_arc()
    }

    /// Component-call memo diagnostics (REQ-231): (hits, misses) across all
    /// tree builds this runtime performed. Useful for hosts and perf probes.
    pub fn component_memo_stats(&self) -> (u64, u64) {
        (
            self.component_memo_hits.get(),
            self.component_memo_misses.get(),
        )
    }

    /// Shared view-tree cache fast path.
    pub(crate) fn cached_view_tree_arc(&self) -> Result<Arc<ViewTree>, Diagnostic> {
        if let Some(tree) = self.cached_view_tree.borrow().as_ref() {
            return Ok(Arc::clone(tree));
        }
        let tree = Arc::new(self.build_view_tree()?);
        *self.cached_view_tree.borrow_mut() = Some(Arc::clone(&tree));
        Ok(tree)
    }

    pub(crate) fn invalidate_view_tree(&self) {
        *self.cached_view_tree.borrow_mut() = None;
    }

    pub(crate) fn invalidate_view_tree_for_bindings(&self, changed: &[String]) {
        if self.cached_view_tree.borrow().is_none() {
            return;
        }
        // Short-circuit on flat declared dependencies with zero heap allocation
        // so matching updates avoid walking the entire ViewTree and locking
        // binding_name per dependency. Lowering paths with per-node deps that
        // aren't in the flat set still run the precise check below.
        let flat_hit = {
            let dependencies = self.view_binding_dependencies.borrow();
            dependencies.iter().any(|name| {
                changed
                    .iter()
                    .any(|ch| crate::diff_update::binding_dep_matches(name, ch))
            })
        };
        if flat_hit || self.has_affected_views_for_bindings(changed) {
            self.invalidate_view_tree();
        }
    }

    pub(crate) fn runtime_lookup(&self) -> RuntimeLookup<'_> {
        RuntimeLookup {
            states: &self.states,
            translations: &self.translations,
            translation_locale_binding: self.translation_locale_binding.as_deref(),
            translation_literal_locale: self.translation_literal_locale.as_deref(),
            translation_fallback_locale: self.translation_fallback_locale.as_deref(),
            materials: &self.materials,
            virtual_list_ranges: &self.virtual_list_ranges,
            virtual_list_totals: &self.virtual_list_totals,
            virtual_list_window_starts: &self.virtual_list_window_starts,
            binding_generations: &self.binding_generations,
            validated_virtual_list_generations: &self.validated_virtual_list_generations,
            tree_visibility_cache: &self.tree_visibility_cache,
            foreach_selection_cache: &self.foreach_selection_cache,
            virtual_list_source_indices: &self.virtual_list_source_indices,
            virtual_list_range_cursors: RefCell::new(HashMap::new()),
            reads: RefCell::new(HashSet::new()),
            notes: &self.lowering_notes,
            last_valid_select_ids: &self.last_valid_select_ids,
            lazy_bindings: &self.lazy_bindings,
            component_memo: &self.component_memo,
            component_dependency_scans: &self.component_dependency_scans,
            component_memo_hits: &self.component_memo_hits,
            component_memo_misses: &self.component_memo_misses,
            components: &self.components,
        }
    }

    pub fn rendered_window_title(&self) -> String {
        let lookup = self.runtime_lookup();
        super::eval::render_template(&self.window.title, &lookup)
            .unwrap_or_else(|_| self.window.title.clone())
    }

    /// Native menus with escaped titles and labels re-resolved against the
    /// active translation catalog and current bindings.
    pub fn rendered_native_menus(&self) -> Vec<crate::app::NativeMenu> {
        fn render_item(
            item: &crate::app::NativeMenuItem,
            lookup: &dyn StateLookup,
        ) -> crate::app::NativeMenuItem {
            let mut rendered = item.clone();
            if !item.separator {
                rendered.label = super::eval::render_template(&item.label, lookup)
                    .unwrap_or_else(|_| item.label.clone());
            }
            rendered.submenu = item
                .submenu
                .iter()
                .map(|child| render_item(child, lookup))
                .collect();
            rendered
        }
        let lookup = self.runtime_lookup();
        self.native_menus
            .iter()
            .map(|menu| {
                crate::app::NativeMenu::new(
                    super::eval::render_template(&menu.title, &lookup)
                        .unwrap_or_else(|_| menu.title.clone()),
                    menu.items
                        .iter()
                        .map(|item| render_item(item, &lookup))
                        .collect(),
                )
            })
            .collect()
    }

    pub(crate) fn build_view_tree(&self) -> Result<ViewTree, Diagnostic> {
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        let started = Instant::now();
        // Notes accumulate across tree builds; draining here means callers
        // see only what the *current* build produced.
        self.lowering_notes.borrow_mut().clear();
        let lookup = self.runtime_lookup();
        let view = lower::lower_widget(&self.view, &lookup, &self.components, &mut Vec::new())
            .map_err(|message| self.diagnostic(1, 1, message))?;
        let dependencies = lookup.reads.borrow().clone();
        let lowered = Instant::now();
        // VirtualList source IDs are stamped by the lowering itself via
        // `virtual_list_range_with_id`: every windowed widget owns a static
        // source id allocated at parse time (both If branches included), so
        // the `ame-vl-{index}-{ordinal}` key on each node is stable across
        // rebuilds even though non-active If branches are no longer lowered
        // (REQ-374/REQ-379).
        let tree = view
            .build()
            .map(|built| built.tree)
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        // Track only the active branches of this snapshot. A state change
        // which switches a branch invalidates the tree and refreshes this set.
        *self.view_binding_dependencies.borrow_mut() = dependencies;
        if profile {
            let mut pending = vec![&tree.root];
            let mut nodes = 0usize;
            while let Some(node) = pending.pop() {
                nodes += 1;
                pending.extend(&node.children);
            }
            eprintln!(
                "ame-ui .ame tree lower={:.2}ms build_validate={:.2}ms nodes={nodes}",
                lowered.duration_since(started).as_secs_f64() * 1000.0,
                Instant::now().duration_since(lowered).as_secs_f64() * 1000.0,
            );
        }
        Ok(tree)
    }

    /// Return the current `.ame` UI as a subtree that can be composed with
    /// Rust-authored `View` nodes during a gradual migration.
    pub fn embedded_view(&self) -> Result<View, Diagnostic> {
        self.view_tree().map(View::embedded_tree)
    }

    /// Resolve where a binding is declared, falling back to `(1, 1)` when the
    /// name isn't a registered host binding. Callers use this instead of the
    /// hard-coded `(1, 1)` so host errors point at the actual declaration.
    pub(crate) fn binding_location(&self, name: &str) -> (usize, usize) {
        self.binding_spans
            .get(name)
            .copied()
            .or_else(|| {
                name.split_once('.')
                    .and_then(|(root, _)| self.binding_spans.get(root).copied())
            })
            .unwrap_or((1, 1))
    }

    pub(crate) fn diagnostic(&self, line: usize, column: usize, message: String) -> Diagnostic {
        Diagnostic {
            source: self.source.clone(),
            line,
            column,
            message,
            related: Vec::new(),
        }
    }
}
