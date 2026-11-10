//! Cancellable background work with coalesced UI-thread notifications.

use std::{
    collections::HashMap,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

mod executor;
use executor::{SubmitError, TaskExecutor, TaskJob, default_pending_limit};

type TaskFn = Box<dyn FnOnce() + Send + 'static>;

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

/// Stable identifier for one background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(u64);

impl TaskId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Observable lifecycle for one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    Queued,
    Running,
    CancelRequested,
    Cancelled,
    TimedOut,
    Completed,
    Failed(String),
    Panicked,
}

impl TaskStatus {
    pub fn is_finished(&self) -> bool {
        matches!(
            self,
            Self::Cancelled | Self::TimedOut | Self::Completed | Self::Failed(_) | Self::Panicked
        )
    }
}

/// Snapshot of task status and its latest optional progress update.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskSnapshot {
    pub id: TaskId,
    pub label: String,
    pub status: TaskStatus,
    /// Progress from 0.0 through 1.0. Non-finite updates clear this value.
    pub progress: Option<f32>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    Cancelled,
    TimedOut,
    Failed(String),
    Panicked,
}

impl TaskError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }
}

type Wake = Arc<dyn Fn(TaskId) + Send + Sync>;
type CancelResult = Arc<dyn Fn() + Send + Sync>;
type RemoveQueued = Arc<dyn Fn(TaskId) + Send + Sync>;

struct TaskControl {
    id: TaskId,
    cancelled: AtomicBool,
    result_discarded: AtomicBool,
    handle_count: AtomicUsize,
    timeout: Option<(Instant, Duration)>,
    notification_pending: AtomicBool,
    revision: AtomicU64,
    notification_revision: AtomicU64,
    snapshot: Mutex<TaskSnapshot>,
    wake: Wake,
    remove_queued: RemoveQueued,
    cancel_result: CancelResult,
    timeout_result: CancelResult,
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

    fn snapshot(&self) -> TaskSnapshot {
        self.expire_timeout_at(Instant::now());
        self.snapshot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn cancel(&self) {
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

    fn cancel_silently(&self) {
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

struct TaskManagerInner {
    tasks: Mutex<HashMap<TaskId, Arc<TaskControl>>>,
    wake: Wake,
    executor: Arc<TaskExecutor>,
    worker_count: usize,
    max_pending: usize,
    keep_finished_until_ack: bool,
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
#[derive(Clone)]
pub struct TaskManager(Arc<TaskManagerInner>);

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

    fn spawn_inner<T>(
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
#[derive(Clone)]
pub struct TaskContext {
    control: Arc<TaskControl>,
}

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
pub struct TaskHandle<T> {
    id: TaskId,
    control: Arc<TaskControl>,
    result: Arc<Mutex<Option<Result<T, TaskError>>>>,
}

impl<T> Drop for TaskHandle<T> {
    fn drop(&mut self) {
        self.control.handle_count.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<T> TaskHandle<T> {
    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn snapshot(&self) -> TaskSnapshot {
        self.control.snapshot()
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }

    /// Take the result once it is available without waiting. Returns `None`
    /// after its owning scope is dropped or a newer keyed request supersedes it.
    pub fn take_result(&self) -> Option<Result<T, TaskError>> {
        let result = self
            .result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if self.control.result_discarded.load(Ordering::Acquire) {
            drop(result);
            None
        } else {
            result
        }
    }
}

/// A group of tasks tied to one screen, document, or other UI lifetime.
/// Dropping it cancels active work and makes every retained task result
/// unavailable, preventing late updates from reaching a disposed owner.
pub struct TaskScope {
    manager: TaskManager,
    tasks: Vec<Weak<TaskControl>>,
    latest: HashMap<String, (TaskId, Weak<TaskControl>)>,
}

impl TaskScope {
    pub fn spawn<T>(
        &mut self,
        label: impl Into<String>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_inner(label.into(), None, task)
    }

    /// Poll a future in this screen-scoped task group. Dropping the scope
    /// cancels its published result just like a synchronous scoped task.
    pub fn spawn_future<T, F>(&mut self, label: impl Into<String>, future: F) -> TaskHandle<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, TaskError>> + Send + 'static,
    {
        self.spawn(label, move |_| pollster::block_on(future))
    }

    fn spawn_inner<T>(
        &mut self,
        label: String,
        timeout: Option<Duration>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        // A completed handle can still hold an unapplied result. Keep its
        // control reachable so dropping the scope invalidates that result;
        // controls owned only by the manager are pruned on the next spawn.
        self.tasks.retain(|weak| {
            weak.upgrade().is_some_and(|task| {
                !task.snapshot().status.is_finished() || Arc::strong_count(&task) > 1
            })
        });
        let handle = self.manager.spawn_inner(label, timeout, task);
        self.tasks.push(Arc::downgrade(&handle.control));
        handle
    }

    /// Start screen-scoped work with an elapsed-time deadline. The timeout
    /// includes time spent queued for a worker. Ame publishes `TimedOut` at
    /// the deadline, though it cannot interrupt a task that ignores context.
    pub fn spawn_with_timeout<T>(
        &mut self,
        label: impl Into<String>,
        timeout: Duration,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_inner(label.into(), Some(timeout), task)
    }

    /// Start work under a replacement key, requesting cancellation of the
    /// previous task with that key. Use [`Self::take_latest_result`] before
    /// applying a result so a completed but delayed older request is discarded.
    pub fn spawn_latest<T>(
        &mut self,
        key: impl Into<String>,
        label: impl Into<String>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_latest_inner(key.into(), label.into(), None, task)
    }

    /// Start a replaceable future request. A newer request for the same key
    /// cancels the older result, and `take_latest_result` rejects stale output.
    pub fn spawn_latest_future<T, F>(
        &mut self,
        key: impl Into<String>,
        label: impl Into<String>,
        future: F,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, TaskError>> + Send + 'static,
    {
        self.spawn_latest(key, label, move |_| pollster::block_on(future))
    }

    /// Start a replaceable request with an elapsed-time deadline. The
    /// previous task under the same key is cancelled and its result becomes
    /// stale, while the new task's timeout includes worker-queue delay. Ame
    /// publishes `TimedOut` at the deadline but cannot interrupt a task that
    /// ignores its context.
    pub fn spawn_latest_with_timeout<T>(
        &mut self,
        key: impl Into<String>,
        label: impl Into<String>,
        timeout: Duration,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.spawn_latest_inner(key.into(), label.into(), Some(timeout), task)
    }

    fn spawn_latest_inner<T>(
        &mut self,
        key: String,
        label: String,
        timeout: Option<Duration>,
        task: impl FnOnce(TaskContext) -> Result<T, TaskError> + Send + 'static,
    ) -> TaskHandle<T>
    where
        T: Send + 'static,
    {
        self.prune_finished_latest();
        if let Some((_, previous)) = self.latest.get(&key)
            && let Some(control) = previous.upgrade()
        {
            control.result_discarded.store(true, Ordering::Release);
            control.cancel();
        }
        let handle = self.spawn_inner(label, timeout, task);
        self.latest
            .insert(key, (handle.id, Arc::downgrade(&handle.control)));
        handle
    }

    fn prune_finished_latest(&mut self) {
        self.latest.retain(|_, (_, weak)| {
            let Some(control) = weak.upgrade() else {
                return false;
            };
            if !control.snapshot().status.is_finished() {
                return true;
            }

            // A retained TaskHandle keeps `is_latest` semantics intact until
            // it is dropped, even if the task manager has already pruned its
            // own finished-task entry.
            control.handle_count.load(Ordering::Acquire) != 0
        });
    }

    /// Whether this handle is still the current request for `key`.
    pub fn is_latest<T>(&self, key: &str, handle: &TaskHandle<T>) -> bool {
        self.latest.get(key).is_some_and(|(id, _)| *id == handle.id)
    }

    /// Cancel the current request for `key` and forget it as the latest one.
    /// Any result already produced but not yet taken is discarded as well.
    /// Returns `true` when the scope had a request registered for this key.
    /// This is useful when a query is cleared or its owning view stops needing
    /// a result before the whole scope is dropped.
    pub fn cancel_latest(&mut self, key: &str) -> bool {
        let Some((_, control)) = self.latest.remove(key) else {
            return false;
        };
        if let Some(control) = control.upgrade() {
            control.result_discarded.store(true, Ordering::Release);
            control.cancel();
        }
        true
    }

    /// Take a result only if `handle` is still the current request for `key`.
    /// A stale result is consumed and dropped so it cannot be applied by
    /// mistake or remain retained in the handle.
    pub fn take_latest_result<T>(
        &self,
        key: &str,
        handle: &TaskHandle<T>,
    ) -> Option<Result<T, TaskError>> {
        if self.is_latest(key, handle) {
            handle.take_result()
        } else {
            drop(handle.take_result());
            None
        }
    }
}

impl Drop for TaskScope {
    fn drop(&mut self) {
        for task in self.tasks.iter().filter_map(Weak::upgrade) {
            // A completed result may still be waiting in a retained handle.
            // Invalidate it as well as cancelling active work so a disposed
            // screen/document cannot accidentally apply stale output later.
            task.result_discarded.store(true, Ordering::Release);
            task.cancel();
        }
    }
}

#[cfg(test)]
#[path = "task/tests.rs"]
mod tests;
