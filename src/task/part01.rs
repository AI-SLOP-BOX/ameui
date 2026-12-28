use super::*;

impl TaskId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Observable lifecycle for one task.
impl TaskStatus {
    pub fn is_finished(&self) -> bool {
        matches!(
            self,
            Self::Cancelled | Self::TimedOut | Self::Completed | Self::Failed(_) | Self::Panicked
        )
    }
}

/// Snapshot of task status and its latest optional progress update.
impl TaskError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }
}

impl TaskControl {
    fn deadline(&self) -> Option<Instant> {
        self.timeout
            .and_then(|(started, timeout)| started.checked_add(timeout))
    }

    fn is_timed_out(&self) -> bool {
        self.timeout
            .is_some_and(|(started, timeout)| started.elapsed() >= timeout)
    }

    fn expire_timeout_at(&self, now: Instant) -> bool {
        if !self.deadline().is_some_and(|deadline| deadline <= now) {
            return false;
        }
        let (changed, was_queued) = {
            let mut snapshot = self
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if snapshot.status.is_finished() {
                (false, false)
            } else {
                let was_queued = snapshot.status == TaskStatus::Queued;
                snapshot.status = TaskStatus::TimedOut;
                self.advance_revision();
                (true, was_queued)
            }
        };
        if changed {
            (self.timeout_result)();
            if was_queued {
                (self.remove_queued)(self.id);
            }
            self.notify();
        }
        changed
    }

    fn notify(&self) {
        if !self.notification_pending.swap(true, Ordering::AcqRel) {
            self.notification_revision
                .store(self.revision.load(Ordering::Acquire), Ordering::Release);
            (self.wake)(self.id);
        }
    }

    fn advance_revision(&self) {
        #[allow(deprecated)]
        let _ = self
            .revision
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |revision| {
                Some(revision.saturating_add(1))
            });
    }

    fn update(&self, update: impl FnOnce(&mut TaskSnapshot) -> bool) {
        let changed = {
            let mut snapshot = self
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if update(&mut snapshot) {
                self.advance_revision();
                true
            } else {
                false
            }
        };
        if changed {
            self.notify();
        }
    }

    pub(super) fn snapshot(&self) -> TaskSnapshot {
        self.expire_timeout_at(Instant::now());
        self.snapshot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(super) fn cancel(&self) {
        let (changed, was_queued) = {
            let mut snapshot = self
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if snapshot.status.is_finished() || self.cancelled.swap(true, Ordering::AcqRel) {
                (false, false)
            } else {
                let was_queued = snapshot.status == TaskStatus::Queued;
                snapshot.status = if was_queued {
                    TaskStatus::Cancelled
                } else {
                    TaskStatus::CancelRequested
                };
                self.advance_revision();
                (true, was_queued)
            }
        };
        if changed {
            if was_queued {
                (self.remove_queued)(self.id);
                (self.cancel_result)();
            }
            self.notify();
        }
    }

    pub(super) fn cancel_silently(&self) {
        let queued_cancelled = {
            let mut snapshot = self
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if snapshot.status.is_finished() {
                false
            } else {
                self.cancelled.store(true, Ordering::Release);
                let queued = snapshot.status == TaskStatus::Queued;
                snapshot.status = if queued {
                    TaskStatus::Cancelled
                } else {
                    TaskStatus::CancelRequested
                };
                self.advance_revision();
                queued
            }
        };
        if queued_cancelled {
            (self.remove_queued)(self.id);
            (self.cancel_result)();
        }
    }

    fn start(&self) -> bool {
        let started = {
            let mut snapshot = self
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if snapshot.status.is_finished() {
                false
            } else if self.cancelled.load(Ordering::Acquire) {
                snapshot.status = TaskStatus::CancelRequested;
                self.advance_revision();
                false
            } else {
                snapshot.status = TaskStatus::Running;
                self.advance_revision();
                true
            }
        };
        self.notify();
        started
    }

    fn finish<T>(
        &self,
        result: &Mutex<Option<Result<T, TaskError>>>,
        output: Result<T, TaskError>,
    ) {
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if snapshot.status.is_finished() {
            return;
        }
        if snapshot.status == TaskStatus::TimedOut
            || self.is_timed_out()
            || matches!(&output, Err(TaskError::TimedOut))
        {
            *result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(Err(TaskError::TimedOut));
            snapshot.status = TaskStatus::TimedOut;
        } else if self.cancelled.load(Ordering::Acquire)
            || matches!(&output, Err(TaskError::Cancelled))
        {
            self.cancelled.store(true, Ordering::Release);
            *result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(Err(TaskError::Cancelled));
            snapshot.status = TaskStatus::Cancelled;
        } else {
            match output {
                Ok(value) => {
                    *result
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Ok(value));
                    snapshot.status = TaskStatus::Completed;
                }
                Err(TaskError::Failed(error)) => {
                    *result
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some(Err(TaskError::Failed(error.clone())));
                    snapshot.status = TaskStatus::Failed(error);
                }
                Err(TaskError::Panicked) => {
                    *result
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some(Err(TaskError::Panicked));
                    snapshot.status = TaskStatus::Panicked;
                }
                Err(TaskError::Cancelled) => unreachable!("handled above"),
                Err(TaskError::TimedOut) => unreachable!("handled above"),
            }
        }
        self.advance_revision();
        drop(snapshot);
        self.notify();
    }
}

impl Drop for TaskManagerInner {
    fn drop(&mut self) {
        let tasks = self
            .tasks
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for task in tasks.values() {
            task.cancel_silently();
        }
        self.executor.shutdown();
    }
}

/// App-wide task owner. Dropping its last owner requests cancellation for all
/// remaining work. [`Self::shutdown`] also prevents clones from submitting new
/// work after their owning window or application has closed. Task closures
/// must check [`TaskContext::is_cancelled`] or call [`TaskContext::checkpoint`]
/// for prompt cooperative cancellation.
impl std::fmt::Debug for TaskManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let active_tasks = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .filter(|task| !task.snapshot().status.is_finished())
            .count();
        formatter
            .debug_struct("TaskManager")
            .field("active_tasks", &active_tasks)
            .field("max_concurrency", &self.0.worker_count)
            .field("max_pending", &self.0.max_pending)
            .field("active_workers", &self.active_workers())
            .finish()
    }
}

#[path = "manager_api.rs"]
mod manager_api;
