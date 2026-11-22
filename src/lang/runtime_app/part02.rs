pub use super::*;

impl AmeRuntime {
    /// Expand or collapse every row of a foldable `List<Record>` binding that
    /// carries an `expanded` Bool field. Tree-wide expand/collapse without a
    /// bespoke host loop; records missing the field are untouched.
    /// Returns the number of rows whose `expanded` field was set.
    pub fn set_expansion(&mut self, binding: &str, expanded: bool) -> Result<usize, Diagnostic> {
        let mut updated = 0;
        match self.states.get_mut(binding) {
            Some(Value::List(items)) => {
                for item in items.iter_mut() {
                    if let Value::Record(fields) = item
                        && let Some(slot) = fields.get_mut("expanded")
                    {
                        *slot = Value::Bool(expanded);
                        updated += 1;
                    }
                }
            }
            Some(_) => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("binding `{binding}` must be a List<Record>"),
                ));
            }
            None => {
                let (line, column) = self.binding_location(binding);
                return Err(self.diagnostic(line, column, format!("unknown binding `{binding}`")));
            }
        }
        if updated > 0 {
            self.invalidate_view_tree_for_bindings(&[binding.to_owned()]);
        }
        Ok(updated)
    }

    /// Record a pending backup snapshot in the host-owned ledger.
    /// Returns the snapshot id, or 0 if the runtime rejects nothing (this API is
    /// always accepted — hosts call this right before they take the bytes).
    pub fn record_backup(
        &mut self,
        label: impl Into<String>,
        size_bytes: u64,
        trigger: crate::backup::BackupTrigger,
    ) -> u64 {
        self.backup_history.record(label, trigger, size_bytes)
    }

    /// Transition a recorded backup. On `Failed`, proposes an error toast when
    /// `set_backup_failure_notify(true)` was enabled (off by default).
    /// Returns false for an unknown snapshot id.
    pub fn complete_backup(
        &mut self,
        id: u64,
        state: crate::backup::BackupState,
        note: Option<String>,
    ) -> bool {
        let detail = note.clone();
        let ok = self.backup_history.mark(id, state, note);
        if ok && state == crate::backup::BackupState::Failed && self.backup_failure_notify {
            let message = match detail {
                Some(note) => format!("Backup failed: {note}"),
                None => "Backup failed".to_owned(),
            };
            self.propose_toast_with_priority(
                message,
                crate::notification::ToastTone::Error,
                crate::notification::ToastPriority::High,
            );
        }
        ok
    }

    /// Save a query to the host-owned registry (capacity 25, least-used evicted).
    pub fn save_search(
        &mut self,
        label: impl Into<String>,
        query: impl Into<String>,
        scope: impl Into<String>,
    ) -> u64 {
        self.search_registry.save(label, query, scope)
    }

    /// Snapshot of the registry (declaration order).
    pub fn saved_searches(&self) -> Vec<crate::search::SavedSearch> {
        self.search_registry.searches()
    }

    /// Apply a saved search: returns its query and records one use.
    pub fn apply_saved_search(&mut self, id: u64) -> Option<String> {
        self.search_registry.apply(id)
    }

    /// Record a use without returning the query.
    pub fn record_search_use(&mut self, id: u64) -> bool {
        self.search_registry.record_use(id)
    }

    /// Rename a saved search.
    pub fn rename_saved_search(&mut self, id: u64, label: impl Into<String>) -> bool {
        self.search_registry.rename(id, label)
    }

    /// Rewrite a saved search's query text.
    pub fn requery_saved_search(&mut self, id: u64, query: impl Into<String>) -> bool {
        self.search_registry.requery(id, query)
    }

    /// Remove a saved search.
    pub fn remove_saved_search(&mut self, id: u64) -> bool {
        self.search_registry.remove(id)
    }

    /// Clear the registry.
    pub fn clear_saved_searches(&mut self) {
        self.search_registry.clear();
    }

    /// Top-`limit` saved searches by usage; ties break by recency.
    pub fn most_used_searches(&self, limit: usize) -> Vec<crate::search::SavedSearch> {
        self.search_registry.most_used(limit)
    }

    /// Enable/disable the automatic failure toast for `complete_backup(Failed)`.
    pub fn set_backup_failure_notify(&mut self, enabled: bool) {
        self.backup_failure_notify = enabled;
    }

    /// Snapshot of the backup ledger (oldest first).
    pub fn backup_history(&self) -> Vec<crate::backup::BackupSnapshot> {
        self.backup_history.snapshots()
    }

    /// Most recent successfully completed snapshot, if any.
    pub fn latest_backup(&self) -> Option<crate::backup::BackupSnapshot> {
        self.backup_history.latest_successful().cloned()
    }

    /// `[pending, verifying, completed, failed]` for badge UIs.
    pub fn backup_counts(&self) -> [usize; 4] {
        self.backup_history.counts()
    }

    /// Drop oldest terminal snapshots until retained bytes fit `max_bytes`.
    /// Returns the evicted entries (hosts delete their backing stores for these ids).
    pub fn prune_backup_budget(&mut self, max_bytes: u64) -> Vec<crate::backup::BackupSnapshot> {
        self.backup_history.prune_to_budget(max_bytes)
    }

    /// Propose a host-owned toast. The entry joins the runtime's bounded
    /// `ToastQueue` (FIFO, 1 s duplicate collapse, auto-expiry); the current
    /// window/headless runtime exposes the same queue via `drain_toasts()`.
    /// Desktop hosts also receive `AmeEvent::ToastProposed` on the next tick.
    pub fn propose_toast(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
    ) {
        self.toast_queue.push(message, tone);
    }

    /// Propose a toast with an explicit priority class.
    pub fn propose_toast_with_priority(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
    ) {
        self.toast_queue.push_with_priority(message, tone, priority);
    }

    /// Propose a toast with an explicit priority and optional retry action id.
    pub fn propose_toast_with_options(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
        retry_action: Option<String>,
    ) {
        self.toast_queue.push_with_retry(
            message,
            tone,
            crate::notification::ToastQueue::DEFAULT_DURATION,
            priority,
            retry_action,
        );
    }

    /// Propose a toast with an explicit priority and optional retry and cancel
    /// action ids (`.ame` `.toast(..., retry: <action>, cancel: <action>)`).
    pub fn propose_toast_with_actions(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
        retry_action: Option<String>,
        cancel_action: Option<String>,
    ) {
        self.toast_queue.push_with_actions(
            message,
            tone,
            crate::notification::ToastQueue::DEFAULT_DURATION,
            priority,
            retry_action,
            cancel_action,
        );
    }

    /// Drain the proposed toasts, clearing the queue. Hosts poll this once
    /// per frame (or after each action dispatch) to see what they must
    /// surface; expired entries are dropped before draining.
    pub fn drain_toasts(&mut self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.take(crate::wasm_time::Instant::now())
    }

    /// Snapshot of the runtime's toast history (newest last), for hosts
    /// that render an inbox/notification-center panel.
    pub fn notification_history(&self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.history()
    }

    /// Dismiss one queued toast by id. Returns false if it was not queued
    /// (already expired or drained into the overlay).
    pub fn dismiss_notification(&mut self, id: u64) -> bool {
        self.toast_queue.dismiss(id)
    }

    /// Dismiss every queued toast. Returns the dismissed entries.
    pub fn dismiss_all_notifications(&mut self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.dismiss_all()
    }

    /// Clear the toast history.
    pub fn clear_notification_history(&mut self) {
        self.toast_queue.clear_history();
    }

    /// Declares a host-owned total row count for a List binding whose
    /// source collection is materialized only for the current virtual
    /// window. Call once per list to declare the authoritative total; the
    /// runtime uses it instead of the visible Vec's length when lowering
    /// windowed VirtualList/ForEach widgets.
    pub fn set_virtual_list_size(&mut self, binding: &str, total_count: usize) {
        if self.virtual_list_totals.get(binding) != Some(&total_count) {
            self.virtual_list_totals
                .insert(binding.to_owned(), total_count);
            self.virtual_list_window_starts
                .insert(binding.to_owned(), 0);
            self.invalidate_view_tree();
        }
    }

    /// Returns the declared total row count for a binding if set, else None.
    pub fn virtual_list_size(&self, binding: &str) -> Option<usize> {
        self.virtual_list_totals.get(binding).copied()
    }

    /// Opt in to layout-move interpolation for this runtime's windows. See
    /// `src/widgets/layout_motion.rs` for the contract (opt-in, off by default,
    /// no layout tree / hit testing changes).
    pub fn set_layout_motion_interpolation(&mut self, enabled: bool) {
        self.layout_motion_interpolation = enabled;
    }

    /// Whether layout-move interpolation is on for this runtime.
    pub fn layout_motion_interpolation(&self) -> bool {
        self.layout_motion_interpolation
    }

    /// Declares bounds for a List binding whose source collection is
    /// materialized only as a window starting at `absolute_start`. `window`
    /// holds exactly the records for `[absolute_start, absolute_start + window.len())`;
    /// the runtime overrides `total_count` in the lowered tree so the
    /// windowed render knows the authoritative size without seeing the full
    /// dataset. Validates bounds eagerly instead of panicking inside lowering.
    /// Headless/CLI convenience: initialize every `lazy: true` list binding
    /// with an empty window so `view_tree()` can build without a live host.
    /// Real hosts that push actual slices are unaffected (the method only
    /// fills bindings that have no window registered yet).
    pub fn initialize_lazy_windows_for_headless(&mut self) {
        // `lazy: true` on a VirtualList only requires a known total count;
        // seeding every List binding's total is harmless for non-lazy lists.
        let lists: Vec<(String, usize)> = self
            .states
            .iter()
            .filter_map(|(name, value)| match value {
                crate::lang::Value::List(items) => Some((name.clone(), items.len())),
                _ => None,
            })
            .collect();
        for (name, total) in lists {
            if self.virtual_list_totals.contains_key(&name) {
                continue;
            }
            self.set_virtual_list_size(&name, total);
        }
    }

    pub fn set_virtual_list_window(
        &mut self,
        binding: &str,
        absolute_start: usize,
        total_count: usize,
        window: Vec<Value>,
    ) -> Result<(), crate::lang::Diagnostic> {
        let window_len = window.len();
        if absolute_start > total_count || window_len > total_count.saturating_sub(absolute_start) {
            return Err(self.diagnostic(
                1,
                1,
                format!(
                    "virtual_list window len {window_len} at absolute_start {absolute_start} exceeds total {total_count}",
                ),
            ));
        }
        let totals_or_starts_changed = self.virtual_list_totals.get(binding) != Some(&total_count)
            || self.virtual_list_window_starts.get(binding) != Some(&absolute_start);
        self.set_binding(binding, Value::List(window))?;
        if totals_or_starts_changed {
            self.virtual_list_totals
                .insert(binding.to_owned(), total_count);
            self.virtual_list_window_starts
                .insert(binding.to_owned(), absolute_start);
            self.virtual_list_ranges.remove(binding);
            self.invalidate_view_tree();
        }
        Ok(())
    }
}
