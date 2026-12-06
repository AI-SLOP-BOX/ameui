pub use super::*;

impl crate::app::App for AmeRuntime {
    fn set_layout_viewport(&mut self, viewport: crate::app::Viewport) {
        let sizes = [f64::from(viewport.width), f64::from(viewport.height)];
        self.set_viewport_dimensions(sizes);
    }

    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        self.app_event_sender = Some(sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        self.task_manager = Some(tasks);
    }

    fn window_title(&self) -> Option<String> {
        Some(self.rendered_window_title())
    }

    fn window_modified(&self) -> bool {
        let Some(name) = self.window.modified_binding.as_deref() else {
            return false;
        };
        matches!(self.state(name), Some(crate::lang::Value::Bool(true)))
    }

    fn zoom_scale(&self) -> f32 {
        let Some(name) = self.window.zoom_binding.as_deref() else {
            return 1.0;
        };
        match self.state(name) {
            Some(crate::lang::Value::Float(value)) if value.is_finite() => *value as f32,
            _ => 1.0,
        }
    }

    fn viewport_insets(&self) -> crate::view::EdgeInsets {
        let Some([top, right, bottom, left]) = self.window.safe_area else {
            return crate::view::EdgeInsets::default();
        };
        crate::view::EdgeInsets { top, right, bottom, left }
    }

    fn on_close_requested(&mut self) -> bool {
        let Some(name) = self.window.close_action.as_deref() else {
            return true;
        };
        // The declared binding is the close-permission flag: `false` vetoes
        // the close so a save dialog can be shown; `true`/missing permits it.
        !matches!(self.state(name), Some(crate::lang::Value::Bool(false)))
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
        // REQ-421: apps without an explicit dark theme follow the host system
        // theme. Return the dark palette once a SystemThemeChanged(dark) event
        // has been received.
        if self.system_dark == Some(true)
            && matches!(self.theme_mode, crate::lang::ThemeMode::Light)
        {
            return crate::theme::Theme::dark();
        }
        self.theme
    }

    fn available_locales(&self) -> Vec<crate::app::Locale> {
        self.catalog_locales()
    }

    fn default_locale(&self) -> crate::app::Locale {
        self.locale_default()
    }

    fn resolved_locale(&self) -> Option<crate::app::Locale> {
        AmeRuntime::resolved_locale(self)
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
        let mut config = self.window.clone();
        config.title = self.rendered_window_title();
        config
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
        if let crate::event::AmeEvent::SystemThemeChanged { dark } = event {
            self.system_dark = Some(*dark);
            return;
        }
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
            if let Some(payload) = action_id.strip_prefix(SELECTION_BINDING_ACTION_PREFIX) {
                let Some((binding, source)) = payload.split_once('|') else {
                    return;
                };
                let Some(value @ crate::event::ActionValue::Selection { .. }) = value.as_ref()
                else {
                    return;
                };
                let Some(next) = crate::selection::apply_selection_binding(
                    self.state(binding),
                    self.state(source),
                    value,
                ) else {
                    return;
                };
                if self.set_binding(binding, next).is_ok() {
                    self.pending_actions.push(HostAction {
                        name: action_id.clone(),
                        value: Some(value.clone()),
                        target: identity,
                    });
                }
                return;
            }
            if let Some(binding) = action_id.strip_prefix(IMPLICIT_BINDING_ACTION_PREFIX) {
                let expected_type = self.state_types.get(binding).copied();
                let binding_value = if value.as_ref().is_some_and(|value| {
                    matches!(value, crate::event::ActionValue::Selection { .. })
                }) {
                    {
                        let payload = value.as_ref().expect("selection payload");
                        let source = match payload {
                            crate::event::ActionValue::Selection { group, .. } => self.state(group),
                            _ => None,
                        };
                        crate::selection::apply_selection_binding(
                            self.state(binding),
                            source,
                            payload,
                        )
                    }
                } else {
                    value
                        .as_ref()
                        .and_then(|value| action_value_to_binding(value, expected_type))
                };
                let Some(binding_value) = binding_value else {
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

pub fn action_value_to_binding(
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

pub fn normalize_shortcut_key(key: &str) -> String {
    key.strip_prefix("Named(")
        .and_then(|key| key.strip_suffix(')'))
        .unwrap_or(key)
        .to_owned()
}

pub struct PreviewApp {
    pub runtime: AmeRuntime,
    pub frame_metrics_output: bool,
    pub layout_inspector_output: bool,
    pub reload_error: Option<String>,
    pub receiver: Receiver<Result<AmeRuntime, String>>,
    pub revision: crate::state::State<u64>,
    pub stop: Arc<AtomicBool>,
    pub watch_wake: Sender<notify::Result<notify::Event>>,
}

impl Drop for PreviewApp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self
            .watch_wake
            .send(Ok(notify::Event::new(notify::EventKind::Other)));
    }
}

impl PreviewApp {
    fn apply_pending_reloads(&mut self) {
        // Register the watcher's revision as a view dependency.
        let _revision = self.revision.get();
        while let Ok(reloaded) = self.receiver.try_recv() {
            let reloaded = reloaded.and_then(|mut runtime| {
                runtime.restore_preview_bindings(&self.runtime);
                let [width, height] = super::VIEWPORT_DIMENSIONS.map(|name| self.runtime.state(name));
                if let [Some(Value::Float(width)), Some(Value::Float(height))] = [width, height] {
                    runtime.set_viewport_dimensions([*width, *height]);
                }
                runtime.frame_metrics_output = self.frame_metrics_output;
                runtime.layout_inspector_output = self.layout_inspector_output;
                runtime.cached_view_tree_arc().map_err(|error| error.to_string())?;
                Ok(runtime)
            });
            match reloaded {
                Ok(runtime) => {
                    self.runtime = runtime;
                    self.reload_error = None;
                }
                Err(diagnostic) => {
                    eprintln!("{diagnostic}");
                    self.reload_error = Some(diagnostic);
                }
            }
        }
    }
}

impl crate::app::App for PreviewApp {
    fn set_layout_viewport(&mut self, viewport: crate::app::Viewport) {
        crate::app::App::set_layout_viewport(&mut self.runtime, viewport);
    }

    fn window_title(&self) -> Option<String> {
        crate::app::App::window_title(&self.runtime)
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        crate::app::App::state_json(&self.runtime, name)
    }

    fn theme(&self) -> crate::theme::Theme {
        crate::app::App::theme(&self.runtime)
    }

    fn available_locales(&self) -> Vec<crate::app::Locale> {
        crate::app::App::available_locales(&self.runtime)
    }

    fn default_locale(&self) -> crate::app::Locale {
        crate::app::App::default_locale(&self.runtime)
    }

    fn resolved_locale(&self) -> Option<crate::app::Locale> {
        crate::app::App::resolved_locale(&self.runtime)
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

    fn zoom_scale(&self) -> f32 {
        crate::app::App::zoom_scale(&self.runtime)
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
        self.apply_pending_reloads();
        self.runtime
            .view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.apply_pending_reloads();
        self.runtime
            .cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod zoom_scale_tests {
    use super::*;

    const ZOOM_SOURCE: &str = r#"
app ZoomScaleProbe {
  window { title: "Zoom" size: 320, 240 min_size: 280, 200 zoom: "zoom" }
  bind zoom: Float = 1.0;
  view { Text("probe") }
}
"#;

    fn probe() -> AmeRuntime {
        crate::lang::compile("zoom_scale_probe.ame", ZOOM_SOURCE).expect("source compiles")
    }

    /// The host bridge reads the declared Float binding; the native draw path
    /// pushes this value into the renderer so `lod_allows` can gate detail.
    #[test]
    fn zoom_scale_reads_bound_float_binding() {
        let mut runtime = probe();
        assert_eq!(crate::app::App::zoom_scale(&runtime), 1.0);
        runtime
            .set_binding("zoom", crate::lang::Value::Float(0.25))
            .unwrap();
        assert_eq!(crate::app::App::zoom_scale(&runtime), 0.25);
        runtime
            .set_binding("zoom", crate::lang::Value::Float(3.5))
            .unwrap();
        assert_eq!(crate::app::App::zoom_scale(&runtime), 3.5);
    }

    /// Non-finite values never reach `lod_allows`: the hook fails closed to
    /// `1.0`, the same neutral scale an app without a `zoom:` setting sees.
    #[test]
    fn zoom_scale_defaults_to_one_for_unset_non_finite_or_wrong_type() {
        let mut runtime = probe();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            runtime
                .states
                .insert("zoom".to_owned(), crate::lang::Value::Float(bad));
            assert_eq!(crate::app::App::zoom_scale(&runtime), 1.0);
        }
        // A corrupt non-Float value also falls back to the neutral scale.
        runtime
            .states
            .insert("zoom".to_owned(), crate::lang::Value::Bool(true));
        assert_eq!(crate::app::App::zoom_scale(&runtime), 1.0);

        // No `zoom:` window setting at all -> default scale.
        let no_zoom = crate::lang::compile(
            "no_zoom_binding.ame",
            r#"app NoZoom { window { title: "N" size: 320, 240 min_size: 280, 200 } view { Text("x") } }"#,
        )
        .expect("source compiles");
        assert_eq!(crate::app::App::zoom_scale(&no_zoom), 1.0);
    }
}
