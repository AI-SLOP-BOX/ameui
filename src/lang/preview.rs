//! Desktop preview wrapper for hot-reloaded Ame programs.

use super::*;

pub(super) struct PreviewApp {
    pub(super) runtime: AmeRuntime,
    pub(super) frame_metrics_output: bool,
    pub(super) layout_inspector_output: bool,
    pub(super) repaint_flash_output: bool,
    pub(super) receiver: Receiver<Result<AmeRuntime, String>>,
    pub(super) revision: crate::state::State<u64>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) watch_wake: Sender<notify::Result<notify::Event>>,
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
    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        crate::app::App::on_event_loop_ready(&mut self.runtime, sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        crate::app::App::on_task_manager_ready(&mut self.runtime, tasks);
    }

    fn layout_direction(&self) -> crate::app::LayoutDirection {
        crate::app::App::layout_direction(&self.runtime)
    }

    fn theme(&self) -> crate::theme::Theme {
        crate::app::App::theme(&self.runtime)
    }

    fn prefers_reduced_motion(&self) -> bool {
        crate::app::App::prefers_reduced_motion(&self.runtime)
    }

    fn window_config(&self) -> WindowConfig {
        crate::app::App::window_config(&self.runtime)
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        crate::app::App::native_menus(&self.runtime)
    }

    fn command_registry(&self) -> crate::command::CommandRegistry {
        crate::app::App::command_registry(&self.runtime)
    }

    fn on_command(&mut self, id: &str) -> bool {
        crate::app::App::on_command(&mut self.runtime, id)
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

    fn show_repaint_flash_overlay(&self) -> bool {
        self.repaint_flash_output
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
                    runtime.preserve_compatible_reload_state(&self.runtime);
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    runtime.repaint_flash_output = self.repaint_flash_output;
                    self.runtime = runtime;
                }
                Err(diagnostic) => eprintln!("{diagnostic}"),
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
                    runtime.preserve_compatible_reload_state(&self.runtime);
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    runtime.repaint_flash_output = self.repaint_flash_output;
                    self.runtime = runtime;
                }
                Err(diagnostic) => eprintln!("{diagnostic}"),
            }
        }
        self.runtime
            .cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }
}
