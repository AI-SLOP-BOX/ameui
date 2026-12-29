use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Debug, Clone)]
pub(crate) struct TaskStatusBindings {
    status: String,
    progress: Option<String>,
}

pub(crate) struct TaskResultBinding {
    status: String,
    progress: Option<String>,
    result: String,
    error: Option<String>,
    read_result: Box<dyn FnMut() -> Option<Result<Value, crate::task::TaskError>> + Send>,
    /// Whether a result was ever delivered to this binding. Snapshots can
    /// briefly show `Completed` after the binding has already consumed the
    /// one-shot result itself; the flag keeps that case from being reported
    /// as "unavailable".
    result_delivered: bool,
}

impl std::fmt::Debug for TaskResultBinding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TaskResultBinding")
            .field("status", &self.status)
            .field("progress", &self.progress)
            .field("result", &self.result)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl AmeRuntime {
    /// Returns the app task manager after the runtime has been attached to a
    /// native event loop. Embedded-language hosts can use this to coordinate
    /// host-owned asynchronous work with the `.ame` application lifecycle.
    pub fn task_manager(&self) -> Option<crate::task::TaskManager> {
        self.task_manager.clone()
    }

    /// Connect a running task to `.ame` host bindings. The status binding must
    /// be a host-owned `String`; the optional progress binding must be a
    /// host-owned `Float?`. Call this after spawning a task and
    /// before its next `TaskUpdated` event is handled. `Async(status)` maps
    /// queued/running/cancelling to `loading`, success to `content`, timeout
    /// to `timeout`, cancellation to `cancelled`, and failure/panic to `error`.
    pub fn bind_task_status(
        &mut self,
        status_binding: &str,
        progress_binding: Option<&str>,
        task_id: crate::task::TaskId,
    ) -> Result<(), Diagnostic> {
        let (line, column) = self
            .binding_spans
            .get(status_binding)
            .copied()
            .unwrap_or((1, 1));
        if !self.bindings.contains(status_binding)
            || self.binding_types.get(status_binding) != Some(&AmeType::String)
        {
            return Err(self.diagnostic(
                line,
                column,
                format!("task status `{status_binding}` must be a host-owned String binding"),
            ));
        }
        if let Some(progress_binding) = progress_binding {
            let progress_type = self.binding_types.get(progress_binding);
            if !self.bindings.contains(progress_binding)
                || !matches!(progress_type, Some(AmeType::Optional(ScalarType::Float)))
            {
                let (line, column) = self
                    .binding_spans
                    .get(progress_binding)
                    .copied()
                    .unwrap_or((1, 1));
                return Err(self.diagnostic(
                    line,
                    column,
                    format!(
                        "task progress `{progress_binding}` must be a host-owned Float? binding"
                    ),
                ));
            }
        }
        let Some(tasks) = self.task_manager.as_ref() else {
            return Err(self.diagnostic(
                line,
                column,
                "task manager is not attached to this runtime yet".to_owned(),
            ));
        };
        let Some(snapshot) = tasks.snapshot_by_id(task_id.get()) else {
            return Err(self.diagnostic(
                line,
                column,
                format!("task {} is no longer available", task_id.get()),
            ));
        };

        // A newer task bound to the same UI fields supersedes updates from
        // older requests, even when the older worker finishes later.
        self.task_status_bindings.retain(|_, bindings| {
            bindings.status != status_binding
                && bindings.progress.as_deref() != Some(status_binding)
                && progress_binding.is_none_or(|progress| {
                    bindings.status != progress && bindings.progress.as_deref() != Some(progress)
                })
        });
        self.task_result_bindings
            .retain(|task_id, _| self.task_status_bindings.contains_key(task_id));
        self.task_status_bindings.insert(
            task_id.get(),
            TaskStatusBindings {
                status: status_binding.to_owned(),
                progress: progress_binding.map(str::to_owned),
            },
        );
        self.update_task_status_bindings(task_id.get(), &snapshot);
        Ok(())
    }

    /// Bind a typed task's one-shot result to a host-owned `.ame` binding.
    ///
    /// `convert` runs on the UI thread after the task completes and should do
    /// only a cheap conversion into the language's `Value` representation.
    /// Keep the returned `TaskHandle` inside a `TaskScope` when the work must
    /// be cancelled and invalidated with a document or screen lifetime.
    pub fn bind_task_result<T: Send + 'static>(
        &mut self,
        status_binding: &str,
        result_binding: &str,
        progress_binding: Option<&str>,
        error_binding: Option<&str>,
        task: crate::task::TaskHandle<T>,
        convert: impl FnOnce(T) -> Value + Send + 'static,
    ) -> Result<(), Diagnostic> {
        let (line, column) = self
            .binding_spans
            .get(result_binding)
            .copied()
            .unwrap_or((1, 1));
        if !self.bindings.contains(result_binding)
            || !self.binding_types.contains_key(result_binding)
        {
            return Err(self.diagnostic(
                line,
                column,
                format!("task result `{result_binding}` must be a host-owned binding"),
            ));
        }

        let mut names = HashSet::new();
        if !names.insert(status_binding)
            || !names.insert(result_binding)
            || progress_binding.is_some_and(|name| !names.insert(name))
            || error_binding.is_some_and(|name| !names.insert(name))
        {
            return Err(self.diagnostic(
                line,
                column,
                "task status, result, progress, and error bindings must be distinct".to_owned(),
            ));
        }
        if let Some(error_binding) = error_binding
            && (self.binding_types.get(error_binding) != Some(&AmeType::String)
                || !self.bindings.contains(error_binding))
        {
            let (line, column) = self
                .binding_spans
                .get(error_binding)
                .copied()
                .unwrap_or((1, 1));
            return Err(self.diagnostic(
                line,
                column,
                format!("task error `{error_binding}` must be a host-owned String binding"),
            ));
        }

        let task_id = task.id();
        self.bind_task_status(status_binding, progress_binding, task_id)?;
        if let Some(error_binding) = error_binding {
            self.set_binding(error_binding, Value::String(String::new()))?;
        }
        let mut convert = Some(convert);
        let read_result = Box::new(move || {
            task.take_result().map(|result| {
                result.and_then(|value| {
                    let convert = convert.take().ok_or(crate::task::TaskError::Panicked)?;
                    catch_unwind(AssertUnwindSafe(|| convert(value)))
                        .map_err(|_| crate::task::TaskError::Panicked)
                })
            })
        });

        // Rebinding any of these UI fields supersedes the previous reader so
        // a late result cannot overwrite the newer request's state.
        let new_bindings: HashSet<&str> = [
            Some(status_binding),
            Some(result_binding),
            progress_binding,
            error_binding,
        ]
        .into_iter()
        .flatten()
        .collect();
        self.task_result_bindings.retain(|_, previous| {
            ![
                Some(previous.status.as_str()),
                previous.progress.as_deref(),
                Some(previous.result.as_str()),
                previous.error.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|name| new_bindings.contains(name))
        });
        self.task_result_bindings.insert(
            task_id.get(),
            TaskResultBinding {
                status: status_binding.to_owned(),
                progress: progress_binding.map(str::to_owned),
                result: result_binding.to_owned(),
                error: error_binding.map(str::to_owned),
                read_result,
                result_delivered: false,
            },
        );
        // Refresh after installing the result reader. This also consumes a
        // result for a task that finished before the host attached bindings.
        if let Some(snapshot) = self
            .task_manager
            .as_ref()
            .and_then(|tasks| tasks.snapshot_by_id(task_id.get()))
        {
            self.task_status_bindings.insert(
                task_id.get(),
                TaskStatusBindings {
                    status: status_binding.to_owned(),
                    progress: progress_binding.map(str::to_owned),
                },
            );
            self.update_task_status_bindings(task_id.get(), &snapshot);
        }
        Ok(())
    }

    pub(crate) fn update_task_status_bindings(
        &mut self,
        task_id: u64,
        snapshot: &crate::task::TaskSnapshot,
    ) {
        let Some(bindings) = self.task_status_bindings.get(&task_id).cloned() else {
            return;
        };
        let mut status = match &snapshot.status {
            crate::task::TaskStatus::Queued
            | crate::task::TaskStatus::Running
            | crate::task::TaskStatus::CancelRequested => "loading",
            crate::task::TaskStatus::Completed => "content",
            crate::task::TaskStatus::Cancelled => "cancelled",
            crate::task::TaskStatus::TimedOut => "timeout",
            crate::task::TaskStatus::Failed(_) | crate::task::TaskStatus::Panicked => "error",
        };

        let result_binding = self.task_result_bindings.get_mut(&task_id).map(|binding| {
            let result = (binding.read_result)();
            if result.is_some() {
                binding.result_delivered = true;
            }
            (
                binding.result.clone(),
                binding.error.clone(),
                result,
                binding.result_delivered,
            )
        });
        let mut error_message = None;
        if let Some((result_binding, error_binding, result, result_delivered)) = result_binding {
            if let Some(result) = result {
                match result {
                    Ok(value) => match self.set_binding(&result_binding, value) {
                        Ok(()) => {
                            if let Some(error_binding) = error_binding.as_deref() {
                                let _ =
                                    self.set_binding(error_binding, Value::String(String::new()));
                            }
                        }
                        Err(error) => {
                            status = "error";
                            error_message = Some(error.message);
                        }
                    },
                    Err(error) => {
                        status = match &error {
                            crate::task::TaskError::Cancelled => "cancelled",
                            crate::task::TaskError::TimedOut => "timeout",
                            crate::task::TaskError::Failed(_)
                            | crate::task::TaskError::Panicked => "error",
                        };
                        error_message = Some(match error {
                            crate::task::TaskError::Cancelled => "Task was cancelled".to_owned(),
                            crate::task::TaskError::TimedOut => "Task timed out".to_owned(),
                            crate::task::TaskError::Failed(message) => message,
                            crate::task::TaskError::Panicked => "Task panicked".to_owned(),
                        });
                    }
                }
            } else if snapshot.status == crate::task::TaskStatus::Completed && !result_delivered {
                // Do not present a stale result when a scope invalidated it or
                // another owner consumed it before this binding was attached.
                // When this binding itself delivered the result earlier in this
                // same update loop, keep the Completed-equivalent status
                // instead of flapping the screen back to error.
                status = "error";
                error_message = Some("Completed task result is unavailable".to_owned());
            }
            if let (Some(error_binding), Some(message)) = (error_binding.as_deref(), error_message)
            {
                let _ = self.set_binding(error_binding, Value::String(message));
            }
        }

        let _ = self.set_binding(&bindings.status, Value::String(status.to_owned()));
        if let Some(progress_binding) = bindings.progress {
            let progress = snapshot
                .progress
                .map(|progress| Value::Float(f64::from(progress)))
                .unwrap_or(Value::Optional(None));
            let _ = self.set_binding(&progress_binding, progress);
        }
        if snapshot.status.is_finished() {
            self.task_status_bindings.remove(&task_id);
            self.task_result_bindings.remove(&task_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_task_result_rejects_status_and_result_sharing_a_binding() {
        let mut runtime = crate::lang::compile(
            "task_binding_probe.ame",
            r#"
app TaskBindingProbe {
  window { title: "Task" size: 320, 240 min_size: 200, 160 }
  bind status: String = "idle";
  bind result: String = "";
  view { Text("{status}") }
}
"#,
        )
        .expect("probe compiles");
        let manager = crate::task::TaskManager::default();
        let handle = manager.spawn("probe", |_| Ok(1_u32));
        let error = runtime
            .bind_task_result(
                "status",
                "status",
                None,
                None,
                handle,
                |value| Value::Int(i64::from(value)),
            )
            .expect_err("status and result bindings must be distinct");
        assert!(error.message.contains("distinct"), "{error}");
    }
}
