use super::{TaskFn, TaskId};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

pub(super) struct TaskJob {
    pub(super) id: TaskId,
    pub(super) run: Option<TaskFn>,
}

#[derive(Clone, Copy)]
pub(super) enum SubmitError {
    ShuttingDown,
    QueueFull,
}

pub(super) fn default_pending_limit(workers: usize) -> usize {
    workers.saturating_mul(64).clamp(64, 2048)
}

#[derive(Default)]
struct ExecutorQueue {
    jobs: VecDeque<TaskJob>,
    shutting_down: bool,
}

pub(super) struct TaskExecutor {
    queue: Mutex<ExecutorQueue>,
    available: Condvar,
    start_lock: Mutex<()>,
    started: AtomicBool,
    pub(super) actual_workers: AtomicUsize,
}

impl TaskExecutor {
    pub(super) fn new() -> Self {
        Self {
            queue: Mutex::new(ExecutorQueue::default()),
            available: Condvar::new(),
            start_lock: Mutex::new(()),
            started: AtomicBool::new(false),
            actual_workers: AtomicUsize::new(0),
        }
    }

    pub(super) fn ensure_workers(self: &Arc<Self>, max_workers: usize) -> usize {
        let _start = self
            .start_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.started.load(Ordering::Acquire) {
            return self.actual_workers.load(Ordering::Acquire);
        }
        if self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .shutting_down
        {
            return 0;
        }
        self.started.store(true, Ordering::Release);
        let mut started = 0;
        for index in 0..max_workers {
            let worker = Arc::clone(self);
            if thread::Builder::new()
                .name(format!("ame-task-worker-{index}"))
                .spawn(move || worker.worker())
                .is_ok()
            {
                started += 1;
            }
        }
        self.actual_workers.store(started, Ordering::Release);
        if started == 0 {
            self.shutdown();
        }
        started
    }

    pub(super) fn submit(&self, job: TaskJob, max_pending: usize) -> Result<(), SubmitError> {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if queue.shutting_down {
            return Err(SubmitError::ShuttingDown);
        }
        if queue.jobs.len() >= max_pending {
            return Err(SubmitError::QueueFull);
        }
        queue.jobs.push_back(job);
        self.available.notify_one();
        Ok(())
    }

    pub(super) fn remove_queued(&self, id: TaskId) {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        queue.jobs.retain(|job| job.id != id);
    }

    pub(super) fn pending_len(&self) -> usize {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .jobs
            .len()
    }

    pub(super) fn shutdown(&self) {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        queue.shutting_down = true;
        self.available.notify_all();
    }

    fn worker(self: Arc<Self>) {
        loop {
            let job = {
                let mut queue = self
                    .queue
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                loop {
                    if let Some(job) = queue.jobs.pop_front() {
                        break Some(job);
                    }
                    if queue.shutting_down {
                        break None;
                    }
                    queue = self
                        .available
                        .wait(queue)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            };
            let Some(mut job) = job else {
                return;
            };
            if let Some(run) = job.run.take() {
                run();
            }
        }
    }
}
