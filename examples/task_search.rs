//! Demonstrates screen-scoped, replaceable background work feeding an `.ame` UI.

use std::time::Duration;

use ame_ui::{
    app::{self, App, WindowConfig},
    event::{ActionValue, AmeEvent},
    lang::{AmeRuntime, Value, compile},
    task::{TaskContext, TaskError, TaskId, TaskManager, TaskScope},
    view::ViewTree,
};

struct TaskSearchApp {
    ui: AmeRuntime,
    search_scope: Option<TaskScope>,
}

impl TaskSearchApp {
    fn start_search(&mut self, query: String) -> Option<TaskId> {
        let scope = self.search_scope.as_mut()?;
        let handle = scope.spawn_latest_with_timeout(
            "search",
            "Search projects",
            Duration::from_secs(3),
            move |context| search_projects(context, query),
        );
        let task_id = handle.id();
        if let Err(error) = self.ui.bind_task_result(
            "status",
            "result",
            Some("progress"),
            Some("error"),
            handle,
            Value::String,
        ) {
            eprintln!("Could not bind search task: {error}");
            return None;
        }
        Some(task_id)
    }
}

fn search_projects(context: TaskContext, query: String) -> Result<String, TaskError> {
    let projects = ["AmeUI", "Kagari", "Yureru", "Ame Sound"];
    let query = query.trim().to_lowercase();
    let mut matches = Vec::new();
    for (index, project) in projects.iter().enumerate() {
        context.checkpoint()?;
        context.report_progress(
            (index + 1) as f32 / projects.len() as f32,
            format!("Checking {project}"),
        );
        std::thread::sleep(Duration::from_millis(180));
        if project.to_lowercase().contains(&query) {
            matches.push(*project);
        }
    }
    context.checkpoint()?;
    if query.is_empty() {
        Ok("Enter a project name to search.".to_owned())
    } else if matches.is_empty() {
        Ok(format!("No projects matched “{query}”."))
    } else {
        Ok(format!("Matches: {}", matches.join(", ")))
    }
}

impl App for TaskSearchApp {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.ui.view_tree().ok()
    }

    fn on_task_manager_ready(&mut self, tasks: TaskManager) {
        App::on_task_manager_ready(&mut self.ui, tasks.clone());
        self.search_scope = Some(tasks.scope());
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::ActionInvoked {
                action_id,
                value: Some(ActionValue::Text(query)),
                ..
            } if action_id == "search_changed" => {
                if let Err(error) = self.ui.set_binding("query", Value::String(query.clone())) {
                    eprintln!("Could not update search query: {error}");
                    return;
                }
                self.start_search(query.clone());
            }
            AmeEvent::TaskUpdated { .. } => App::on_event(&mut self.ui, event),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_result_updates_the_ame_async_screen_after_worker_completion() {
        let mut app = TaskSearchApp {
            ui: compile("task_search.ame", include_str!("task_search.ame")).unwrap(),
            search_scope: None,
        };
        let tasks = TaskManager::with_max_concurrency(1);
        App::on_task_manager_ready(&mut app, tasks.clone());
        let task_id = app
            .start_search("Kagari".to_owned())
            .expect("the runtime attaches its host task manager");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);

        while std::time::Instant::now() < deadline
            && app.ui.state("status") != Some(&Value::String("content".to_owned()))
        {
            app.on_event(&AmeEvent::TaskUpdated {
                task_id: task_id.get(),
            });
            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            app.ui.state("result"),
            Some(&Value::String("Matches: Kagari".to_owned()))
        );
        assert_eq!(
            app.ui.state("status"),
            Some(&Value::String("content".into()))
        );
        assert!(app.ui.view_tree().is_ok());
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(TaskSearchApp {
        ui: compile("task_search.ame", include_str!("task_search.ame"))?,
        search_scope: None,
    })?;
    Ok(())
}
