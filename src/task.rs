use crate::wasm_time::Instant;
use std::{
    collections::HashMap,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

mod executor;
use executor::{SubmitError, TaskExecutor, TaskJob, default_pending_limit};

type TaskFn = Box<dyn FnOnce() + Send + 'static>;

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

/// Stable identifier for one background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(u64);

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

struct TaskManagerInner {
    tasks: Mutex<HashMap<TaskId, Arc<TaskControl>>>,
    wake: Wake,
    executor: Arc<TaskExecutor>,
    worker_count: usize,
    max_pending: usize,
    keep_finished_until_ack: bool,
}

#[derive(Clone)]
pub struct TaskManager(Arc<TaskManagerInner>);

#[derive(Clone)]
pub struct TaskContext {
    control: Arc<TaskControl>,
}

pub struct TaskHandle<T> {
    id: TaskId,
    control: Arc<TaskControl>,
    result: Arc<Mutex<Option<Result<T, TaskError>>>>,
}

pub struct TaskScope {
    manager: TaskManager,
    tasks: Vec<Weak<TaskControl>>,
    latest: HashMap<String, (TaskId, Weak<TaskControl>)>,
}

#[cfg(test)]
#[path = "task/tests.rs"]
mod tests;

mod part01;
mod part02;
