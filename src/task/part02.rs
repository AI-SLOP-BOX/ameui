use super::*;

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
        } else if let Some(ready) = result {
            if matches!(ready, Err(TaskError::TimedOut)) {
                self.control.result_discarded.store(true, Ordering::Release);
            }
            Some(ready)
        } else if matches!(self.control.snapshot().status, TaskStatus::TimedOut) {
            self.control.result_discarded.store(true, Ordering::Release);
            Some(Err(TaskError::TimedOut))
        } else {
            None
        }
    }
}

/// A group of tasks tied to one screen, document, or other UI lifetime.
/// Dropping it cancels active work and makes every retained task result
/// unavailable, preventing late updates from reaching a disposed owner.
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

    pub(super) fn spawn_inner<T>(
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

    pub(super) fn prune_finished_latest(&mut self) {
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
