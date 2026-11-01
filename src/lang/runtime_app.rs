//! AmeRuntime integration with the native application lifecycle.

use super::*;

impl crate::app::App for AmeRuntime {
    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        self.app_event_sender = Some(sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        self.task_manager = Some(tasks);
    }

    fn layout_direction(&self) -> crate::app::LayoutDirection {
        self.translation_locale_binding
            .as_ref()
            .and_then(|binding| self.states.get(binding))
            .and_then(|value| match value {
                Value::String(locale) => Some(locale.as_str()),
                _ => None,
            })
            .filter(|locale| locale_is_right_to_left(locale))
            .map_or(crate::app::LayoutDirection::LeftToRight, |_| {
                crate::app::LayoutDirection::RightToLeft
            })
    }

    fn theme(&self) -> crate::theme::Theme {
        let mut theme = match self.theme {
            ThemeMode::Light => crate::theme::Theme::light(),
            ThemeMode::Dark => crate::theme::Theme::dark(),
            ThemeMode::Carbon => crate::theme::Theme::carbon_black(),
            ThemeMode::System if self.system_theme_dark => crate::theme::Theme::dark(),
            ThemeMode::System => crate::theme::Theme::light(),
        };
        if let Some([red, green, blue]) = self.theme_overrides.accent {
            theme = theme.with_accent(vello::peniko::Color::from_rgb8(red, green, blue));
        }
        if let Some([red, green, blue]) = self.theme_overrides.background {
            theme.background = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.surface {
            theme.surface = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.border {
            theme.surface_border = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.text {
            theme.text = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.secondary_text {
            theme.secondary_text = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.placeholder_text {
            theme.placeholder_text = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.input_background {
            theme.input_background = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some([red, green, blue]) = self.theme_overrides.input_border {
            theme.input_border = vello::peniko::Color::from_rgb8(red, green, blue);
        }
        if let Some(density) = self.theme_overrides.density {
            theme = theme.with_density(density);
        }
        if let Some(value) = self.theme_overrides.spacing_xsmall {
            theme.spacing.xsmall = value;
        }
        if let Some(value) = self.theme_overrides.spacing_small {
            theme.spacing.small = value;
        }
        if let Some(value) = self.theme_overrides.spacing_medium {
            theme.spacing.medium = value;
        }
        if let Some(value) = self.theme_overrides.spacing_large {
            theme.spacing.large = value;
        }
        if let Some(value) = self.theme_overrides.spacing_xlarge {
            theme.spacing.xlarge = value;
        }
        if let Some(value) = self.theme_overrides.spacing_xxlarge {
            theme.spacing.xxlarge = value;
        }
        if let Some(radius) = self.theme_overrides.panel_radius {
            theme.panel_radius = radius;
        }
        if let Some(padding) = self.theme_overrides.panel_padding_x {
            theme.panel_padding_x = padding;
        }
        if let Some(padding) = self.theme_overrides.panel_padding_y {
            theme.panel_padding_y = padding;
        }
        if let Some(radius) = self.theme_overrides.control_radius {
            theme.control_radius = radius;
        }
        if let Some(radius) = self.theme_overrides.input_radius {
            theme.input_radius = radius;
        }
        if let Some(width) = self.theme_overrides.scrollbar_width {
            theme.scrollbar_width = width;
        }
        if let Some(width) = self.theme_overrides.scrollbar_hover_width {
            theme.scrollbar_hover_width = width;
        }
        if let Some(inset) = self.theme_overrides.scrollbar_inset {
            theme.scrollbar_inset = inset;
        }
        if let Some(auto_hide) = self.theme_overrides.scrollbar_auto_hide {
            theme.scrollbar_auto_hide = auto_hide;
        }
        if let Some(delay) = self.theme_overrides.scrollbar_auto_hide_delay_ms {
            theme.scrollbar_auto_hide_delay_ms = delay;
        }
        if let Some(duration) = self.theme_overrides.scrollbar_fade_duration_ms {
            theme.scrollbar_fade_duration_ms = duration;
        }
        if let Some(opacity) = self.theme_overrides.scrollbar_opacity {
            theme.scrollbar_opacity = opacity;
        }
        if let Some(opacity) = self.theme_overrides.scrollbar_hover_opacity {
            theme.scrollbar_hover_opacity = opacity;
        }
        if let Some(scale) = self.theme_overrides.motion_scale {
            theme = theme.with_motion_scale(scale);
        }
        if let Some(size) = self.theme_overrides.body_size {
            theme.typography.body_size = size;
        }
        if let Some(size) = self.theme_overrides.input_size {
            theme.typography.input_size = size;
        }
        if let Some(size) = self.theme_overrides.title_size {
            theme.typography.title_size = size;
        }
        if let Some(size) = self.theme_overrides.caption_size {
            theme.typography.caption_size = size;
        }
        if let Some(size) = self.theme_overrides.button_small_size {
            theme.typography.button_small_size = size;
        }
        if let Some(size) = self.theme_overrides.button_regular_size {
            theme.typography.button_regular_size = size;
        }
        if let Some(size) = self.theme_overrides.button_large_size {
            theme.typography.button_large_size = size;
        }
        if self.accessibility_adaptation.high_contrast {
            theme = theme.with_high_contrast();
        }
        theme
    }

    fn prefers_reduced_motion(&self) -> bool {
        self.accessibility_adaptation.reduced_motion
    }

    fn window_config(&self) -> WindowConfig {
        self.window.clone()
    }

    fn content_max_width(&self) -> Option<f32> {
        self.content_max_width
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        self.native_menus.clone()
    }

    fn command_registry(&self) -> crate::command::CommandRegistry {
        AmeRuntime::command_registry(self)
    }

    fn on_command(&mut self, id: &str) -> bool {
        match self.dispatch_command_action(id, crate::event::KeyModifiers::default()) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("ame: command `{id}` failed: {error}");
                false
            }
        }
    }

    fn on_native_menu_action(&mut self, id: &str) {
        if let Err(error) = self.dispatch_command_action(id, crate::event::KeyModifiers::default())
        {
            eprintln!("ame: native menu action `{id}` failed: {error}");
        }
    }

    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        let platform = crate::platform::DesktopPlatform::current();
        let key = normalize_shortcut_key(key);
        let matches_static = |shortcut: &&Shortcut| {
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
        };
        let dynamic = self.shortcuts.iter().find(|shortcut| {
            let Some(binding) = &shortcut.binding else {
                return false;
            };
            let Some(Value::String(pattern)) = self.states.get(binding) else {
                return false;
            };
            crate::event::Shortcut::parse(pattern)
                .is_ok_and(|parsed| parsed.matches(&key, modifiers))
        });
        let shortcut = dynamic.or_else(|| {
            self.shortcuts
                .iter()
                .filter(|shortcut| shortcut.binding.is_none())
                .find(matches_static)
        });
        let Some(shortcut) = shortcut else {
            return false;
        };
        let action = shortcut.action.clone();
        self.dispatch_command_action(&action, modifiers).is_ok()
    }

    fn has_global_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty()
    }

    fn exit_requested(&self) -> bool {
        matches!(self.states.get("exit_requested"), Some(Value::Bool(true)))
    }

    fn on_close_requested(&mut self) -> bool {
        self.on_close_action.is_none()
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        if self.frame_metrics_output
            && let Some(total_ms) = metrics.input_to_present_ms
        {
            eprintln!(
                "amec input frame={} release_to_present_return={:.2}ms to_redraw_start={:.2}ms redraw_to_present_return={:.2}ms pre_dispatch={:.2}ms app_event={:.2}ms widget_dispatch={:.2}ms frame_work={:.2}ms unaccounted={:.2}ms",
                metrics.frame_index,
                total_ms,
                metrics.input_to_redraw_start_ms.unwrap_or_default(),
                metrics.redraw_to_present_return_ms.unwrap_or_default(),
                metrics.input_pre_dispatch_ms.unwrap_or_default(),
                metrics.input_app_event_ms.unwrap_or_default(),
                metrics.input_widget_dispatch_ms.unwrap_or_default(),
                metrics.tree_build_ms
                    + metrics.ui_record_ms
                    + metrics.canvas_record_ms
                    + metrics.gpu_submit_ms,
                metrics.input_unaccounted_ms().unwrap_or_default(),
            );
        }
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
        }
    }

    fn show_frame_metrics_overlay(&self) -> bool {
        self.frame_metrics_output
    }

    fn show_layout_inspector_overlay(&self) -> bool {
        self.layout_inspector_output
    }

    fn show_repaint_flash_overlay(&self) -> bool {
        self.repaint_flash_output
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
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_DIALOG_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileDialogCompletion>(payload) {
                Ok(completion) => {
                    let value =
                        Value::Optional(completion.path.map(|path| Box::new(Value::String(path))));
                    if let Err(error) = self.set_binding(&completion.binding, value) {
                        eprintln!("ame: could not apply file dialog result: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file dialog completion message: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::SystemThemeChanged { dark } = event
            && self.theme == ThemeMode::System
        {
            self.system_theme_dark = *dark;
        }
        if matches!(event, crate::event::AmeEvent::CloseRequested)
            && let Some(action) = self.on_close_action.clone()
        {
            self.states
                .insert("exit_requested".to_owned(), Value::Bool(false));
            self.invalidate_view_tree();
            if let Err(error) = self.invoke_action(&action) {
                eprintln!("ame: close handler `{action}` failed: {error}");
            }
        }
        if let crate::event::AmeEvent::TaskUpdated { task_id } = event
            && let Some(snapshot) = self
                .task_manager
                .as_ref()
                .and_then(|tasks| tasks.snapshot_by_id(*task_id))
        {
            self.update_task_status_bindings(*task_id, &snapshot);
        }
        if let crate::event::AmeEvent::Resized { width, height } = event {
            let mut viewport_changed = false;
            if self.viewport_width != *width {
                self.viewport_width = *width;
                let generation = self
                    .binding_generations
                    .entry("__viewport_width".to_owned())
                    .or_default();
                *generation = generation.saturating_add(1);
                viewport_changed = true;
            }
            if self.viewport_height != *height {
                self.viewport_height = *height;
                let generation = self
                    .binding_generations
                    .entry("__viewport_height".to_owned())
                    .or_default();
                *generation = generation.saturating_add(1);
                viewport_changed = true;
            }
            if viewport_changed {
                self.invalidate_view_tree();
            }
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
        if let crate::event::AmeEvent::ActionInvoked {
            target,
            action_id,
            value,
        } = event
        {
            // Compile-time validation guarantees that declared button actions
            // exist; runtime evaluation can still fail (for example overflow).
            let identity = self
                .cached_view_tree_arc()
                .ok()
                .and_then(|tree| tree.node(*target).map(|node| node.identity.clone()));
            if let Some(id) = action_id.strip_prefix("__ame_managed_overlay_dismiss__") {
                let show_binding = format!("show_{id}");
                let binding = if matches!(self.states.get(id), Some(Value::Bool(true))) {
                    Some(id)
                } else if matches!(self.states.get(&show_binding), Some(Value::Bool(true))) {
                    Some(show_binding.as_str())
                } else {
                    None
                };
                if let Some(binding) = binding {
                    self.states.insert(binding.to_owned(), Value::Bool(false));
                    let generation = self
                        .binding_generations
                        .entry(binding.to_owned())
                        .or_default();
                    *generation = generation.saturating_add(1);
                    self.invalidate_view_tree();
                }
                return;
            }
            if let Some(payload) = action_id.strip_prefix("__ame_dock__") {
                let mut fields = payload.split('|');
                let (Some(binding), Some(on_change), Some(kind), Some(node), None) = (
                    fields.next(),
                    fields.next(),
                    fields.next(),
                    fields.next(),
                    fields.next(),
                ) else {
                    return;
                };
                let Some(Value::String(serialized)) = self.states.get(binding).cloned() else {
                    return;
                };
                let layout = if serialized.trim().is_empty() {
                    self.dock_initial_layouts.get(binding).cloned()
                } else {
                    crate::docking::DockLayout::from_json(&serialized).ok()
                };
                let Some(mut layout) = layout else { return };
                let dock_action = match (kind, value.as_ref()) {
                    ("activate", Some(ActionValue::Text(panel))) => {
                        Some(crate::docking::DockAction::ActivatePanel {
                            tab_group: node.to_owned(),
                            panel: panel.clone(),
                        })
                    }
                    ("resize", Some(ActionValue::Number(ratio))) if ratio.is_finite() => {
                        Some(crate::docking::DockAction::ResizeSplit {
                            split: node.to_owned(),
                            ratio: *ratio as f32,
                        })
                    }
                    ("close", Some(ActionValue::Text(panel))) => {
                        Some(crate::docking::DockAction::ClosePanel {
                            panel: panel.clone(),
                        })
                    }
                    ("open", Some(ActionValue::Text(panel))) => {
                        Some(crate::docking::DockAction::OpenPanel {
                            tab_group: node.to_owned(),
                            panel: panel.clone(),
                        })
                    }
                    ("drop", Some(value)) => crate::docking::DockAction::from_drop_event(
                        &format!("ame.dock.group.{node}"),
                        value,
                    ),
                    _ => None,
                };
                let Some(dock_action) = dock_action else {
                    return;
                };
                if layout.apply_action(dock_action).is_err() {
                    return;
                }
                let Ok(updated) = layout.to_json() else {
                    return;
                };
                if updated == serialized {
                    return;
                }
                self.states
                    .insert(binding.to_owned(), Value::String(updated.clone()));
                let generation = self
                    .binding_generations
                    .entry(binding.to_owned())
                    .or_default();
                *generation = generation.saturating_add(1);
                self.invalidate_view_tree();
                let _ = self.invoke_action_with_context(
                    on_change,
                    Some(ActionValue::Text(updated)),
                    identity,
                    self.current_modifiers,
                );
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

impl AmeRuntime {
    pub(super) fn launch_file_dialog(&mut self, spec: &FileDialogAction) -> Result<(), Diagnostic> {
        let Some(sender) = self.app_event_sender.clone() else {
            return Err(self.diagnostic(
                1,
                1,
                "native file dialogs require the desktop runtime".to_owned(),
            ));
        };
        let mut dialog = crate::platform::NativeFileDialog::new();
        if let Some(title) = &spec.title {
            dialog = dialog.set_title(title.clone());
        }
        if let Some(directory) = &spec.directory {
            dialog = dialog.set_directory(directory.clone());
        }
        if let Some(file_name) = &spec.file_name {
            dialog = dialog.set_file_name(file_name.clone());
        }
        if let Some(filter_name) = &spec.filter_name {
            let extensions = spec
                .extensions
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            dialog = dialog.add_filter(filter_name.clone(), &extensions);
        }
        let binding = spec.binding.clone();
        let complete = move |path: Option<std::path::PathBuf>| {
            let completion = FileDialogCompletionMessage {
                binding,
                path: path.map(|path| path.to_string_lossy().into_owned()),
            };
            let Ok(payload) = serde_json::to_string(&completion) else {
                return;
            };
            let _ = sender.send(format!("{FILE_DIALOG_COMPLETION_PREFIX}{payload}"));
        };
        match spec.operation {
            FileDialogOperation::PickFile => dialog.pick_file_async(complete),
            FileDialogOperation::SaveFile => dialog.save_file_async(complete),
            FileDialogOperation::PickFolder => dialog.pick_folder_async(complete),
        }
        Ok(())
    }
}

#[derive(serde::Serialize)]
struct FileDialogCompletionMessage {
    binding: String,
    path: Option<String>,
}
