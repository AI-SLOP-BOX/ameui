use super::*;

impl crate::app::App for AmeRuntime {
    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        self.app_event_sender = Some(sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        self.task_manager = Some(tasks);
    }

    fn window_title(&self) -> Option<String> {
        Some(self.window.title.clone())
    }

    fn asset_store(&self) -> crate::asset::AssetStore {
        self.assets.clone()
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        self.state(name).map(super::value_to_json)
    }

    fn accessibility_adaptation(&self) -> crate::lang::AccessibilityAdaptation {
        self.accessibility_adaptation
    }

    fn layout_motion_interpolation(&self) -> bool {
        self.layout_motion_interpolation || self.accessibility_adaptation.layout_motion
    }

    fn drain_toasts(&mut self) -> Vec<crate::notification::ToastEntry> {
        AmeRuntime::drain_toasts(self)
    }

    fn theme(&self) -> crate::theme::Theme {
        self.theme
    }

    fn font_family(&self) -> Option<&str> {
        self.font_profile
            .as_ref()
            .and_then(|profile| profile.default_family.as_deref())
    }

    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        self.font_profile.as_ref()
    }

    fn window_config(&self) -> WindowConfig {
        self.window.clone()
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        self.native_menus.clone()
    }

    fn on_native_menu_action(&mut self, id: &str) {
        if let Err(error) = self.invoke_action(id) {
            eprintln!("ame: native menu action `{id}` failed: {error}");
        }
    }

    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        if self.pending_shortcut_capture.is_some() {
            return self.capture_shortcut_key(key, modifiers);
        }
        let platform = crate::platform::DesktopPlatform::current();
        let key = normalize_shortcut_key(key);
        let Some(shortcut) = self.shortcuts.iter().find(|shortcut| {
            let expected_control = shortcut.modifiers.control
                || (shortcut.modifiers.primary
                    && platform != crate::platform::DesktopPlatform::MacOs);
            let expected_super = shortcut.modifiers.super_key
                || (shortcut.modifiers.primary
                    && platform == crate::platform::DesktopPlatform::MacOs);
            shortcut.key.eq_ignore_ascii_case(&key)
                && modifiers.shift == shortcut.modifiers.shift
                && modifiers.alt == shortcut.modifiers.alt
                && modifiers.control == expected_control
                && modifiers.super_key == expected_super
        }) else {
            return false;
        };
        let action = shortcut.action.clone();
        self.invoke_action_with_context(&action, None, None, modifiers)
            .is_ok()
    }

    fn has_global_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty() || self.pending_shortcut_capture.is_some()
    }

    fn captures_keyboard_input(&self) -> bool {
        self.pending_shortcut_capture.is_some()
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        if self.frame_metrics_output && metrics.frame_index.is_multiple_of(30) {
            eprintln!(
                "amec metrics frame={} fps={:.1} interval={:.2}ms tree={:.2}ms ui={:.2}ms canvas={:.2}ms canvas_texture_draws={} canvas_texture_bytes={} canvas_tree_reused={} gpu_submit_cpu={:.2}ms nodes={} cache_text={:.2}MiB cache_image={:.2}MiB cache_assets={:.2}MiB cache_entries={} scenes={} text_buffers={} slow={}",
                metrics.frame_index,
                metrics.frames_per_second,
                metrics.frame_interval_ms,
                metrics.tree_build_ms,
                metrics.ui_record_ms,
                metrics.canvas_record_ms,
                metrics.canvas_texture_draws,
                metrics.canvas_texture_bytes_referenced,
                metrics.reused_view_tree,
                metrics.gpu_submit_ms,
                metrics.node_count,
                metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.entries,
                metrics.cache.scene_entries,
                metrics.cache.text_buffers,
                metrics.slow_frame,
            );
            if let Some(count) = metrics.input_release_count {
                eprintln!(
                    "amec metrics input frame={} count={} dispatch={:.3}ms pre_dispatch={:.3}ms to_present={:.3}ms redraw_to_present={:.3}ms unaccounted={:.3}ms",
                    metrics.frame_index,
                    count,
                    metrics.input_dispatch_ms.unwrap_or(0.0),
                    metrics.input_pre_dispatch_ms.unwrap_or(0.0),
                    metrics.input_to_present_ms.unwrap_or(0.0),
                    metrics.redraw_to_present_return_ms.unwrap_or(0.0),
                    metrics.input_unaccounted_ms().unwrap_or(0.0),
                );
            }
        }
    }

    fn show_frame_metrics_overlay(&self) -> bool {
        self.frame_metrics_output
    }

    fn show_layout_inspector_overlay(&self) -> bool {
        self.layout_inspector_output
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.view_tree().ok()
    }

    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        self.view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn set_virtual_list_ranges(&mut self, ranges: &HashMap<String, Range<usize>>) {
        if self.virtual_list_ranges != *ranges {
            self.virtual_list_ranges.clone_from(ranges);
            self.invalidate_view_tree();
        }
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::NotificationRetry { action_id }
        | crate::event::AmeEvent::NotificationCancel { action_id } = event
        {
            // Retry/Cancel requested against a failure toast; re-dispatch the
            // same local action. Hosts that override on_event may customize this.
            let _ = self.invoke_action(action_id);
            return;
        }
        if let crate::event::AmeEvent::TaskUpdated { task_id } = event
            && let Some(snapshot) = self
                .task_manager
                .as_ref()
                .and_then(|tasks| tasks.snapshot_by_id(*task_id))
        {
            self.update_task_status_bindings(*task_id, &snapshot);
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_DIALOG_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileDialogCompletion>(payload) {
                Ok(completion) => self.handle_file_dialog_completion(completion),
                Err(error) => eprintln!("ame: invalid file dialog completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_READ_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileReadCompletion>(payload) {
                Ok(completion) => {
                    let value = Value::Optional(
                        completion
                            .content
                            .map(|content| Box::new(Value::String(content))),
                    );
                    if let Err(error) = self.set_binding(&completion.into, value) {
                        eprintln!("ame: could not apply file read result: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file read completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_WRITE_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileWriteCompletion>(payload) {
                Ok(completion) => {
                    let value = Value::Optional(Some(Box::new(Value::Bool(completion.success))));
                    if let Err(error) = self.set_binding(&completion.status, value) {
                        eprintln!("ame: could not apply file write status: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file write completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::Key { modifiers, .. } = event {
            self.current_modifiers = *modifiers;
        } else if matches!(
            event,
            crate::event::AmeEvent::Focused(false)
                | crate::event::AmeEvent::AppSuspended
                | crate::event::AmeEvent::CloseRequested
        ) {
            self.current_modifiers = crate::event::KeyModifiers::default();
        }
        if matches!(
            event,
            crate::event::AmeEvent::Focused(false) | crate::event::AmeEvent::AppSuspended
        ) && self.pending_shortcut_capture.is_some()
        {
            self.finish_shortcut_capture();
        }
        if let crate::event::AmeEvent::ActionInvoked {
            target,
            action_id,
            value,
        } = event
        {
            self.fire_haptic(self.haptic_kind_for_target(*target), action_id.clone());
            // Compile-time validation guarantees that declared button actions
            // exist; runtime evaluation can still fail (for example overflow).
            let target_info = self.cached_view_tree_arc().ok().and_then(|tree| {
                tree.node(*target).map(|node| {
                    let sort_binding = match &node.kind {
                        crate::view::ViewKind::Button {
                            action_id: Some(button_action),
                            action_value: Some(button_value),
                            sort_field_binding: Some(field_binding),
                            sort_descending_binding,
                            ..
                        } if button_action == action_id
                            && matches!(value, Some(ActionValue::Text(value)) if value == button_value) =>
                        {
                            Some((
                                field_binding.clone(),
                                sort_descending_binding.clone(),
                                button_value.clone(),
                            ))
                        }
                        _ => None,
                    };
                    (node.identity.clone(), sort_binding)
                })
            });
            let identity = target_info.as_ref().map(|(identity, _)| identity.clone());
            if let Some(group_key) = action_id.strip_prefix(SHORTCUT_GROUP_ACTION_PREFIX) {
                let state_key = format!("{SHORTCUT_GROUP_COLLAPSED_PREFIX}{group_key}");
                let collapsed = matches!(self.states.get(&state_key), Some(Value::Bool(true)));
                self.states.insert(state_key, Value::Bool(!collapsed));
                self.invalidate_view_tree();
                return;
            }
            if let Some(action) = action_id.strip_prefix(SHORTCUT_RESET_ACTION_PREFIX) {
                self.reset_shortcut_bindings();
                let _ =
                    self.invoke_action_with_context(action, None, identity, self.current_modifiers);
                return;
            }
            if let Some(payload) = action_id.strip_prefix(SHORTCUT_RECORD_ACTION_PREFIX) {
                let Some((binding, action)) = payload.split_once('|') else {
                    return;
                };
                let Some(ActionValue::Text(binding_id)) = value.as_ref() else {
                    return;
                };
                if !self.bindings.contains(binding) || !self.host_actions.contains(action) {
                    return;
                }
                self.pending_shortcut_capture = Some(PendingShortcutCapture {
                    binding: binding.to_owned(),
                    binding_id: binding_id.clone(),
                    action: action.to_owned(),
                });
                self.states.insert(
                    SHORTCUT_RECORDING_STATE.to_owned(),
                    Value::String(binding_id.clone()),
                );
                self.invalidate_view_tree();
                let _ = self.invoke_action_with_context(
                    action,
                    Some(ActionValue::Text(binding_id.clone())),
                    identity,
                    self.current_modifiers,
                );
                return;
            }
            if let Some(binding) = action_id.strip_prefix(super::ACCUMULATE_BINDING_ACTION_PREFIX) {
                let expected_type = self.state_types.get(binding).copied();
                let delta = match value.as_ref() {
                    Some(ActionValue::Number(delta)) if delta.is_finite() => *delta,
                    _ => {
                        return;
                    }
                };
                let current = self.states.get(binding).cloned();
                let next = match (current, expected_type) {
                    (Some(Value::Float(current)), _) => Value::Float(current + delta),
                    (Some(Value::Int(current)), _) => {
                        let rounded =
                            (delta.round() as i64).clamp(i64::MIN as i64, i64::MAX as i64);
                        Value::Int(current.saturating_add(rounded))
                    }
                    (Some(_), _) | (None, _) => return,
                };
                if self.set_binding(binding, next).is_ok() {
                    self.pending_actions.push(HostAction {
                        name: action_id.clone(),
                        value: value.clone(),
                        target: identity,
                    });
                }
                return;
            }
            if let Some(binding) = action_id.strip_prefix(IMPLICIT_BINDING_ACTION_PREFIX) {
                let expected_type = self.state_types.get(binding).copied();
                let Some(binding_value) = value
                    .as_ref()
                    .and_then(|value| action_value_to_binding(value, expected_type))
                else {
                    return;
                };
                if self.set_binding(binding, binding_value).is_ok() {
                    self.pending_actions.push(HostAction {
                        name: action_id.clone(),
                        value: value.clone(),
                        target: identity,
                    });
                }
            } else {
                if let Some((field_binding, descending_binding, selected_field)) =
                    target_info.and_then(|(_, sort_binding)| sort_binding)
                {
                    let same_field = matches!(
                        self.state(&field_binding),
                        Some(Value::String(current)) if current == &selected_field
                    );
                    let _ = self.set_binding(&field_binding, Value::String(selected_field));
                    if let Some(descending_binding) = descending_binding {
                        let descending = if same_field {
                            !matches!(self.state(&descending_binding), Some(Value::Bool(true)))
                        } else {
                            false
                        };
                        let _ = self.set_binding(&descending_binding, Value::Bool(descending));
                    }
                }
                let _ = self.invoke_action_with_context(
                    action_id,
                    value.clone(),
                    identity,
                    self.current_modifiers,
                );
            }
        }
    }
}

pub(crate) fn action_value_to_binding(
    value: &ActionValue,
    expected_type: Option<AmeType>,
) -> Option<Value> {
    match value {
        ActionValue::Text(value) => match expected_type {
            Some(AmeType::Int) => value.parse::<i64>().ok().map(Value::Int),
            Some(AmeType::Float) => value
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .map(Value::Float),
            _ => Some(Value::String(value.clone())),
        },
        ActionValue::Checked(value) => Some(Value::Bool(*value)),
        ActionValue::Drop { payload, .. } => match expected_type {
            Some(AmeType::String) | None => Some(Value::String(payload.clone())),
            _ => None,
        },
        ActionValue::Number(value) if value.is_finite() => match expected_type {
            Some(AmeType::Int)
                if value.fract() == 0.0
                    && *value >= i64::MIN as f64
                    && *value <= i64::MAX as f64 =>
            {
                Some(Value::Int(*value as i64))
            }
            Some(AmeType::Float) | None => Some(Value::Float(*value)),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn normalize_shortcut_key(key: &str) -> String {
    key.strip_prefix("Named(")
        .and_then(|key| key.strip_suffix(')'))
        .unwrap_or(key)
        .to_owned()
}

pub(crate) struct PreviewApp {
    pub(crate) runtime: AmeRuntime,
    pub(crate) frame_metrics_output: bool,
    pub(crate) layout_inspector_output: bool,
    pub(crate) reload_error: Option<String>,
    pub(crate) receiver: Receiver<Result<AmeRuntime, String>>,
    pub(crate) revision: crate::state::State<u64>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) watch_wake: Sender<notify::Result<notify::Event>>,
}

impl Drop for PreviewApp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self
            .watch_wake
            .send(Ok(notify::Event::new(notify::EventKind::Other)));
    }
}

impl crate::app::App for PreviewApp {
    fn window_title(&self) -> Option<String> {
        crate::app::App::window_title(&self.runtime)
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        crate::app::App::state_json(&self.runtime, name)
    }

    fn theme(&self) -> crate::theme::Theme {
        crate::app::App::theme(&self.runtime)
    }

    fn font_family(&self) -> Option<&str> {
        crate::app::App::font_family(&self.runtime)
    }

    fn font_data(&self) -> Vec<&[u8]> {
        crate::app::App::font_data(&self.runtime)
    }

    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        crate::app::App::font_profile(&self.runtime)
    }

    fn window_config(&self) -> WindowConfig {
        crate::app::App::window_config(&self.runtime)
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        crate::app::App::native_menus(&self.runtime)
    }

    fn on_native_menu_action(&mut self, id: &str) {
        crate::app::App::on_native_menu_action(&mut self.runtime, id);
    }

    fn scroll_physics(&self) -> crate::platform::ScrollPhysics {
        crate::app::App::scroll_physics(&self.runtime)
    }

    fn content_max_width(&self) -> Option<f32> {
        crate::app::App::content_max_width(&self.runtime)
    }

    fn set_virtual_list_ranges(&mut self, ranges: &HashMap<String, Range<usize>>) {
        crate::app::App::set_virtual_list_ranges(&mut self.runtime, ranges);
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        crate::app::App::on_event(&mut self.runtime, event);
    }

    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        crate::app::App::on_shortcut(&mut self.runtime, key, modifiers)
    }

    fn has_global_shortcuts(&self) -> bool {
        crate::app::App::has_global_shortcuts(&self.runtime)
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        self.runtime.frame_metrics_output = self.frame_metrics_output;
        crate::app::App::on_frame_metrics(&mut self.runtime, metrics);
    }

    fn show_frame_metrics_overlay(&self) -> bool {
        self.frame_metrics_output
    }

    fn show_layout_inspector_overlay(&self) -> bool {
        self.layout_inspector_output
    }

    fn development_error_overlay_message(&self) -> Option<&str> {
        self.reload_error.as_deref()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.try_shared_view_tree().ok().flatten()
    }

    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        // Reading this state registers the preview as a dependent view so a
        // successful compile from the watcher requests a fresh frame.
        let _revision = self.revision.get();
        while let Ok(reloaded) = self.receiver.try_recv() {
            match reloaded {
                Ok(mut runtime) => {
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    self.runtime = runtime;
                    self.reload_error = None;
                }
                Err(diagnostic) => {
                    eprintln!("{diagnostic}");
                    self.reload_error = Some(diagnostic);
                }
            }
        }
        self.runtime
            .view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        // Keep the preview's watcher revision dependency while sharing the
        // runtime's cached immutable tree with the window loop.
        let _revision = self.revision.get();
        while let Ok(reloaded) = self.receiver.try_recv() {
            match reloaded {
                Ok(mut runtime) => {
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    self.runtime = runtime;
                    self.reload_error = None;
                }
                Err(diagnostic) => {
                    eprintln!("{diagnostic}");
                    self.reload_error = Some(diagnostic);
                }
            }
        }
        self.runtime
            .cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }
}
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
        self.toast_queue.take(std::time::Instant::now())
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
