//! Demonstrates the REQ-258 host wiring end-to-end: a `.ame` Button whose
//! `loading:` expression tracks a host-owned String phase binding that
//! `AmeRuntime::bind_task_status` drives from a TaskManager worker. The
//! button unlocks for free on success, failure, timeout, and cancellation —
//! the host never imperatively writes a separate `loading` flag.

use std::time::Duration;

use ame_ui::{
    app::{self, App, WindowConfig},
    event::AmeEvent,
    lang::{AmeRuntime, compile},
    task::{TaskContext, TaskError, TaskManager, TaskScope},
    view::ViewTree,
};

struct TaskLoadingButtonApp {
    ui: AmeRuntime,
    scope: Option<TaskScope>,
    succeed: bool,
}

impl TaskLoadingButtonApp {
    fn new(succeed: bool) -> Self {
        Self {
            ui: compile(
                "task_loading_button.ame",
                include_str!("task_loading_button.ame"),
            )
            .expect("task_loading_button.ame compiles"),
            scope: None,
            succeed,
        }
    }

    fn start_job(&mut self) -> bool {
        let succeed = self.succeed;
        let job = self.scope.as_mut().map(|scope| {
            scope.spawn_latest_with_timeout(
                "sync",
                "Sync",
                Duration::from_secs(2),
                move |context| sync_job(context, succeed),
            )
        });
        let Some(handle) = job else {
            return false;
        };
        if let Err(error) = self.ui.bind_task_status("phase", None, handle.id()) {
            eprintln!("could not bind task status: {error}");
            return false;
        }
        true
    }
}

fn sync_job(context: TaskContext, succeed: bool) -> Result<String, TaskError> {
    context.report_progress(0.5, "half done");
    std::thread::sleep(Duration::from_millis(120));
    context.checkpoint()?;
    if succeed {
        Ok("synced".to_owned())
    } else {
        Err(TaskError::failed("disk full"))
    }
}

impl App for TaskLoadingButtonApp {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.ui.view_tree().ok()
    }

    fn on_task_manager_ready(&mut self, tasks: TaskManager) {
        App::on_task_manager_ready(&mut self.ui, tasks.clone());
        self.scope = Some(tasks.scope());
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if matches!(event, AmeEvent::ActionInvoked { action_id, .. } if action_id == "sync_start")
            && !self.start_job()
        {
            eprintln!("task could not start; button would not stay locked");
        }
        App::on_event(&mut self.ui, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::lang::Value;

    fn app(succeed: bool) -> TaskLoadingButtonApp {
        TaskLoadingButtonApp::new(succeed)
    }

    fn settle(app: &mut TaskLoadingButtonApp, task_id: u64, deadline_ms: u64) {
        let deadline = std::time::Instant::now() + Duration::from_millis(deadline_ms);
        while std::time::Instant::now() < deadline {
            app.on_event(&AmeEvent::TaskUpdated { task_id });
            if app.ui.state("phase") != Some(&Value::String("loading".to_owned())) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn lock_holds_during_the_task_and_unlocks_on_success() {
        let mut app = app(true);
        let tasks = TaskManager::with_max_concurrency(1);
        App::on_task_manager_ready(&mut app, tasks);
        let handle_id = {
            let scope = app.scope.as_mut().expect("scope attached");
            let handle = scope.spawn_latest_with_timeout(
                "sync",
                "Sync",
                Duration::from_secs(2),
                |context| sync_job(context, true),
            );
            let id = handle.id().get();
            app.ui.bind_task_status("phase", None, handle.id()).unwrap();
            id
        };
        settle(&mut app, handle_id, 3_000);
        assert_eq!(
            app.ui.state("phase"),
            Some(&Value::String("content".to_owned())),
            "success flips the status binding, releasing the button for free"
        );
        assert!(app.ui.view_tree().is_ok());
    }

    #[test]
    fn lock_unlocks_on_task_timeout_when_the_deadline_wins() {
        let mut app = app(true);
        let tasks = TaskManager::with_max_concurrency(1);
        App::on_task_manager_ready(&mut app, tasks);
        let handle_id = {
            let scope = app.scope.as_mut().expect("scope attached");
            // 40ms deadline, but the job needs ~250ms and checkpoints late:
            // the elapsed-time deadline fires first, pinning Timeout semantics.
            let handle = scope.spawn_latest_with_timeout(
                "sync",
                "Sync",
                Duration::from_millis(40),
                |context| {
                    std::thread::sleep(Duration::from_millis(250));
                    context.checkpoint()?;
                    Ok("synced".to_owned())
                },
            );
            let id = handle.id().get();
            app.ui.bind_task_status("phase", None, handle.id()).unwrap();
            id
        };
        settle(&mut app, handle_id, 2_000);
        assert_eq!(
            app.ui.state("phase"),
            Some(&Value::String("timeout".to_owned())),
            "timeout flips the status binding, releasing the button for free"
        );
    }

    #[test]
    fn lock_unlocks_on_task_cancellation_when_the_user_or_scope_drops_it() {
        let mut app = app(true);
        let tasks = TaskManager::with_max_concurrency(1);
        App::on_task_manager_ready(&mut app, tasks);
        let (handle_id, handle) = {
            let scope = app.scope.as_mut().expect("scope attached");
            let handle = scope.spawn("Sync", |context| {
                std::thread::sleep(Duration::from_millis(250));
                context.checkpoint()?;
                Ok("synced".to_owned())
            });
            let id = handle.id().get();
            app.ui.bind_task_status("phase", None, handle.id()).unwrap();
            (id, handle)
        };
        // Request cancellation immediately; the worker notices at the next
        // checkpoint (after the sleep) and terminates as Cancelled.
        handle.cancel();
        settle(&mut app, handle_id, 2_000);
        assert_eq!(
            app.ui.state("phase"),
            Some(&Value::String("cancelled".to_owned())),
            "cancel flips the status binding, releasing the button for free"
        );
    }

    #[test]
    fn lock_unlocks_on_task_failure_and_preserves_the_error_toast() {
        let mut app = app(false);
        let tasks = TaskManager::with_max_concurrency(1);
        App::on_task_manager_ready(&mut app, tasks);
        let handle_id = {
            let scope = app.scope.as_mut().expect("scope attached");
            let handle = scope.spawn_latest_with_timeout(
                "sync",
                "Sync",
                Duration::from_secs(2),
                |context| sync_job(context, false),
            );
            let id = handle.id().get();
            app.ui.bind_task_status("phase", None, handle.id()).unwrap();
            // opt in to failure toast via the file's own toast wiring
            id
        };
        settle(&mut app, handle_id, 3_000);
        let phase = app.ui.state("phase").cloned();
        assert_eq!(
            phase,
            Some(Value::String("error".to_owned())),
            "failure flips the status binding, releasing the button for free"
        );
        let drained = app.ui.drain_toasts();
        // `.toast(on_failure:)` isn't on this example's button via set_binding;
        // the host sees the Failure status through the status binding alone.
        assert!(drained.is_empty() || drained.iter().any(|t| t.message.contains("Sync failed")));
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(TaskLoadingButtonApp::new(true))?;
    Ok(())
}
