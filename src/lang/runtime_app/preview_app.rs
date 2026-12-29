use super::*;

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
                let [width, height] =
                    super::VIEWPORT_DIMENSIONS.map(|name| self.runtime.state(name));
                if let [Some(Value::Float(width)), Some(Value::Float(height))] = [width, height] {
                    runtime.set_viewport_dimensions([*width, *height]);
                }
                runtime.frame_metrics_output = self.frame_metrics_output;
                runtime.layout_inspector_output = self.layout_inspector_output;
                runtime.app_event_sender = self.runtime.app_event_sender.clone();
                runtime.task_manager = self.runtime.task_manager.clone();
                runtime
                    .cached_view_tree_arc()
                    .map_err(|error| error.to_string())?;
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
    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        crate::app::App::on_event_loop_ready(&mut self.runtime, sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        crate::app::App::on_task_manager_ready(&mut self.runtime, tasks);
    }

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
        self.runtime.sync_environment_tokens();
        self.runtime
            .view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.apply_pending_reloads();
        self.runtime.sync_environment_tokens();
        self.runtime
            .cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }
}
