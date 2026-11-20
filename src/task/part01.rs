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
                snapshot.status = TaskStatus::Cancelled;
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

impl Default for TaskManager {
    fn default() -> Self {
        let workers = thread::available_parallelism()
            .map_or(4, usize::from)
            .clamp(2, 8);
        Self::build(|_| {}, workers, default_pending_limit(workers), false)
    }
}

impl TaskManager {
    pub(crate) fn new(wake: impl Fn(TaskId) + Send + Sync + 'static) -> Self {
        let workers = thread::available_parallelism()
            .map_or(4, usize::from)
            .clamp(2, 8);
        Self::build(wake, workers, default_pending_limit(workers), true)
    }

    /// Create a polling task manager with a bounded number of worker threads.
    /// The count is clamped to 1–32. The pending queue is limited to 64 jobs
    /// per worker; use [`Self::with_limits`] to choose both limits explicitly.
    pub fn with_max_concurrency(max_concurrency: usize) -> Self {
        let workers = max_concurrency.clamp(1, 32);
        Self::build(|_| {}, workers, default_pending_limit(workers), false)
    }

    /// Create a polling manager with explicit worker and pending-queue limits.
    /// Worker count is clamped to 1–32 and pending capacity to 1–65,536. If
    /// the queue is full, a new task immediately fails with the message
    /// `task queue is full` instead of retaining unbounded work in memory.
    pub fn with_limits(max_concurrency: usize, max_pending: usize) -> Self {
        Self::build(
            |_| {},
            max_concurrency.clamp(1, 32),
            max_pending.clamp(1, 65_536),
            false,
        )
    }

    /// Number of worker threads created so far. Workers start lazily when the
    /// first task is submitted, so this is zero for an unused manager.
    pub fn active_workers(&self) -> usize {
        self.0.executor.actual_workers.load(Ordering::Acquire)
    }

    /// Number of tasks waiting for a worker. Running tasks are not included.
    pub fn pending_tasks(&self) -> usize {
        self.0.executor.pending_len()
    }

    /// Maximum number of tasks allowed to wait for a worker.
    pub fn max_pending_tasks(&self) -> usize {
        self.0.max_pending
    }

    /// Read the latest lifecycle snapshot for a task from its event identifier.
    /// The event loop delivers this ID through [`crate::event::AmeEvent::TaskUpdated`].
    /// Completed snapshots remain available until that notification is acknowledged.
    pub fn snapshot_by_id(&self, id: u64) -> Option<TaskSnapshot> {
        self.0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&TaskId(id))
            .map(|task| task.snapshot())
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let tasks = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tasks
            .values()
            .filter(|task| {
                !task
                    .snapshot
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .status
                    .is_finished()
            })
            .filter_map(|task| task.deadline())
            .min()
    }

    pub(crate) fn expire_due(&self, now: Instant) -> bool {
        let tasks = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut changed = false;
        for task in tasks.values() {
            changed |= task.expire_timeout_at(now);
        }
        changed
    }

    fn build(
        wake: impl Fn(TaskId) + Send + Sync + 'static,
        workers: usize,
        max_pending: usize,
        keep_finished_until_ack: bool,
    ) -> Self {
        let executor = Arc::new(TaskExecutor::new());
        Self(Arc::new(TaskManagerInner {
            tasks: Mutex::new(HashMap::new()),
            wake: Arc::new(wake),
            executor,
            worker_count: workers,
            max_pending,
            keep_finished_until_ack,
        }))
    }

    /// Start a named worker task. Progress and completion notifications are
    /// coalesced until the UI event loop acknowledges the task update.
    pub fn spawn<T>(
        &self,
        label: impl Into<String>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_inner(label.into(), None, task)
    }

    /// Poll a `Send` future on Ame's bounded task pool and publish its typed
    /// result through the same non-blocking `TaskHandle` lifecycle as `spawn`.
    /// The future must not depend on a runtime that is only entered by some
    /// other executor (for example, a Tokio runtime); use that runtime's own
    /// integration when it is required.
    pub fn spawn_future<T, F>(&self, label: impl Into<String>, future: F) -> TaskHandle<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, TaskError>> + Send + 'static,
    {
        self.spawn(label, move |_| pollster::block_on(future))
    }

    /// Start work with an elapsed-time deadline. The timeout includes time
    /// spent queued for a worker. Ame's event loop publishes `TimedOut` at the
    /// deadline; a task that ignores its context still cannot be interrupted,
    /// but its eventual result is discarded.
    pub fn spawn_with_timeout<T>(
        &self,
        label: impl Into<String>,
        timeout: Duration,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_inner(label.into(), Some(timeout), task)
    }

    pub(super) fn spawn_inner<T>(
        &self,
        label: String,
        timeout: Option<Duration>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        let id = TaskId(NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed));
        let result = Arc::new(Mutex::new(None));
        let cancelled_result = Arc::clone(&result);
        let cancel_result: CancelResult = Arc::new(move || {
            let mut result = cancelled_result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if result.is_none() {
                *result = Some(Err(TaskError::Cancelled));
            }
        });
        let timeout_result_value = Arc::clone(&result);
        let timeout_result: CancelResult = Arc::new(move || {
            let mut result = timeout_result_value
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if result.is_none() {
                *result = Some(Err(TaskError::TimedOut));
            }
        });
        let executor = Arc::downgrade(&self.0.executor);
        let remove_queued: RemoveQueued = Arc::new(move |task_id| {
            if let Some(executor) = executor.upgrade() {
                executor.remove_queued(task_id);
            }
        });
        let control = Arc::new(TaskControl {
            id,
            cancelled: AtomicBool::new(false),
            result_discarded: AtomicBool::new(false),
            handle_count: AtomicUsize::new(1),
            timeout: timeout.map(|timeout| (Instant::now(), timeout)),
            notification_pending: AtomicBool::new(false),
            revision: AtomicU64::new(0),
            notification_revision: AtomicU64::new(0),
            snapshot: Mutex::new(TaskSnapshot {
                id,
                label,
                status: TaskStatus::Queued,
                progress: None,
                message: None,
            }),
            wake: Arc::clone(&self.0.wake),
            remove_queued,
            cancel_result,
            timeout_result,
        });
        {
            let mut tasks = self
                .0
                .tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            tasks.retain(|_, task| {
                !task.snapshot().status.is_finished()
                    || (self.0.keep_finished_until_ack
                        && task.notification_pending.load(Ordering::Acquire))
            });
            tasks.insert(id, Arc::clone(&control));
        }
        let worker_result = Arc::clone(&result);
        let worker_control = Arc::clone(&control);
        let context = TaskContext {
            control: Arc::clone(&control),
        };
        let job = TaskJob {
            id,
            run: Some(Box::new(move || {
                if !worker_control.start() {
                    worker_control.finish(&worker_result, Err(TaskError::Cancelled));
                    return;
                }
                let output = if worker_control.is_timed_out() {
                    Err(TaskError::TimedOut)
                } else {
                    match catch_unwind(AssertUnwindSafe(|| task(context))) {
                        Ok(output) => output,
                        Err(_) => Err(TaskError::Panicked),
                    }
                };
                worker_control.finish(&worker_result, output);
            })),
        };
        let worker_count = self.0.executor.ensure_workers(self.0.worker_count);
        let submit_error = if worker_count == 0 {
            Some("task manager is shutting down")
        } else {
            match self.0.executor.submit(job, self.0.max_pending) {
                Ok(()) => {
                    // A concurrent cancel or timeout may win before the job
                    // is inserted. Re-check after submission to close that
                    // race and release the queue slot immediately.
                    if control.snapshot().status.is_finished() {
                        self.0.executor.remove_queued(id);
                    }
                    None
                }
                Err(SubmitError::ShuttingDown) => Some("task manager is shutting down"),
                Err(SubmitError::QueueFull) => Some("task queue is full"),
            }
        };
        if let Some(message) = submit_error {
            let message = message.to_owned();
            *result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(Err(TaskError::Failed(message.clone())));
            control.update(|snapshot| {
                snapshot.status = TaskStatus::Failed(message);
                true
            });
        }
        TaskHandle {
            id,
            control,
            result,
        }
    }

    /// Create a screen- or document-scoped group. Dropping the scope requests
    /// cancellation and invalidates pending results for every task started
    /// through it, including results already completed but not yet taken.
    pub fn scope(&self) -> TaskScope {
        TaskScope {
            manager: self.clone(),
            tasks: Vec::new(),
            latest: HashMap::new(),
        }
    }

    /// Cancel all tasks that have not yet reached a terminal state.
    pub fn cancel_all(&self) {
        let tasks = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for task in tasks.values() {
            task.cancel();
        }
    }

    /// Stop accepting work and request cancellation for all current tasks.
    /// Existing `TaskManager` and `TaskScope` clones remain safe to hold, but
    /// any later submission through them completes as a failed task.
    pub fn shutdown(&self) {
        // Close the submission gate first. A concurrent spawn either entered
        // the queue before this point and is cancelled below, or is rejected.
        self.0.executor.shutdown();
        self.cancel_all();
    }

    pub(crate) fn acknowledge(&self, id: TaskId) {
        let mut tasks = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut wake_again = None;
        let finished = tasks.get(&id).is_some_and(|task| {
            let snapshot = task
                .snapshot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            task.notification_pending.store(false, Ordering::Release);
            let revision = task.revision.load(Ordering::Acquire);
            let notified_revision = task.notification_revision.load(Ordering::Acquire);
            if revision != notified_revision {
                // A worker published a newer snapshot while the UI was
                // handling the coalesced notification. Queue one follow-up so
                // the UI cannot remain stuck on an older status or progress.
                task.notification_revision
                    .store(revision, Ordering::Release);
                task.notification_pending.store(true, Ordering::Release);
                wake_again = Some(Arc::clone(&task.wake));
                false
            } else {
                snapshot.status.is_finished()
            }
        });
        if finished {
            tasks.remove(&id);
        }
        drop(tasks);
        if let Some(wake) = wake_again {
            wake(id);
        }
    }
}

/// Per-task context for cooperative cancellation and progress updates.
impl TaskContext {
    pub fn id(&self) -> TaskId {
        self.control.id
    }

    pub fn is_cancelled(&self) -> bool {
        self.control.cancelled.load(Ordering::Acquire)
    }

    /// Returns whether this task's elapsed-time deadline has passed.
    pub fn is_timed_out(&self) -> bool {
        self.control.is_timed_out()
    }

    pub fn checkpoint(&self) -> Result<(), TaskError> {
        if self.is_cancelled() {
            Err(TaskError::Cancelled)
        } else if self.is_timed_out() {
            Err(TaskError::TimedOut)
        } else {
            Ok(())
        }
    }

    pub fn report_progress(&self, progress: f32, message: impl Into<String>) {
        if self.is_cancelled() || self.is_timed_out() {
            return;
        }
        let progress = if progress.is_finite() {
            Some(progress.clamp(0.0, 1.0))
        } else {
            None
        };
        let message = message.into();
        let control = &self.control;
        self.control.update(|snapshot| {
            if snapshot.status.is_finished()
                || control.cancelled.load(Ordering::Acquire)
                || control.is_timed_out()
            {
                return false;
            }
            let next_message = (!message.is_empty()).then_some(message);
            if snapshot.progress == progress && snapshot.message == next_message {
                return false;
            }
            snapshot.progress = progress;
            snapshot.message = next_message;
            true
        });
    }
}

/// A typed result handle. Poll it from the UI thread; never block the event
/// loop waiting for completion.
impl<T> Drop for TaskHandle<T> {
    fn drop(&mut self) {
        self.control.handle_count.fetch_sub(1, Ordering::AcqRel);
    }
}
