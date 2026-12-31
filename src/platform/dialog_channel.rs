//! Typed, poison-safe UI-thread completion channel for `NativeFileDialog` (#110).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::NativeFileDialog;

/// Outcome of a native file or folder dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
pub enum DialogOutcome {
    Picked(PathBuf),
    PickedMultiple(Vec<PathBuf>),
    Cancelled,
    Error(String),
}

#[derive(Debug)]
struct DialogHandleInner<T> {
    queue: VecDeque<T>,
    completed: bool,
    cancelled: bool,
    android_request_code: Option<i32>,
}

/// Queue-backed, poison-safe completion handle for async dialogs.
///
/// Unlike a single-slot `Option<T>`, multiple completions never overwrite each
/// other, and a panicked producer never poisons future `try_take` / `drain` calls.
#[derive(Debug)]
pub struct FileDialogHandle<T> {
    inner: Arc<Mutex<DialogHandleInner<T>>>,
}

impl<T> Clone for FileDialogHandle<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> Default for FileDialogHandle<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FileDialogHandle<T> {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(DialogHandleInner {
                queue: VecDeque::new(),
                completed: false,
                cancelled: false,
                android_request_code: None,
            })),
        }
    }

    /// Pushes a completion item unless the handle has been cancelled (#127).
    pub fn push(&self, item: T) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if guard.cancelled {
            return;
        }
        guard.queue.push_back(item);
        guard.completed = true;
    }

    /// Pops the oldest pending completion on the UI thread, if any.
    pub fn try_take(&self) -> Option<T> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.queue.pop_front()
    }

    /// Drains all pending completions in FIFO order.
    pub fn drain(&self) -> Vec<T> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.queue.drain(..).collect()
    }

    pub fn is_empty(&self) -> bool {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.queue.is_empty()
    }

    /// Number of queued, undrained completions (#127).
    pub fn len(&self) -> usize {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.queue.len()
    }

    /// True once at least one completion has been delivered, even after `try_take`/`drain` (#127).
    pub fn is_completed(&self) -> bool {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.completed
    }

    /// Associates an in-flight Android SAF request code so [`Self::cancel`] wakes it (#1367).
    pub fn bind_android_request_code(&self, request_code: i32) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if guard.cancelled {
            drop(guard);
            #[cfg(any(target_os = "android", test))]
            super::mobile_and_wasm_dialogs::cancel_android_file_dialog(request_code);
            return;
        }
        guard.android_request_code = Some(request_code);
    }

    /// Returns the currently bound Android SAF request code, if any (#1367).
    pub fn android_request_code(&self) -> Option<i32> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .android_request_code
    }

    /// Cancels this handle, clearing any queued items and suppressing late outcomes (#127).
    pub fn cancel(&self) {
        let android_code = {
            let mut guard = self
                .inner
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            guard.cancelled = true;
            guard.queue.clear();
            guard.android_request_code.take()
        };
        #[cfg(any(target_os = "android", test))]
        if let Some(code) = android_code {
            super::mobile_and_wasm_dialogs::cancel_android_file_dialog(code);
        }
        #[cfg(not(any(target_os = "android", test)))]
        let _ = android_code;
    }

    /// True if [`Self::cancel`] has been called on this handle (#127).
    pub fn is_cancelled(&self) -> bool {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.cancelled
    }

    /// Returns a guard that cancels this handle when dropped unless disarmed (#1367).
    pub fn cancel_on_drop(&self) -> FileDialogCancelGuard<T> {
        FileDialogCancelGuard {
            handle: self.clone(),
            armed: true,
        }
    }
}

/// Cancels a [`FileDialogHandle`] on drop (e.g. host teardown) unless [`Self::disarm`] is called (#1367).
pub struct FileDialogCancelGuard<T> {
    handle: FileDialogHandle<T>,
    armed: bool,
}

impl<T> FileDialogCancelGuard<T> {
    /// Returns `true` if dropping this guard will cancel the associated handle.
    pub fn is_armed(&self) -> bool {
        self.armed
    }

    /// Cancels the associated handle immediately and disarms the guard.
    pub fn cancel_now(mut self) {
        if self.armed {
            self.armed = false;
            self.handle.cancel();
        }
    }

    /// Prevents cancellation when this guard is dropped.
    pub fn disarm(mut self) {
        self.armed = false;
    }
}

impl<T> Drop for FileDialogCancelGuard<T> {
    fn drop(&mut self) {
        if self.armed {
            self.handle.cancel();
        }
    }
}

/// Lifecycle-scoped registry of pending [`FileDialogHandle`]s (#1367).
///
/// Cancels every still-registered handle (and wakes any bound Android SAF
/// requests) when [`Self::cancel_all`] is called or when the registry is dropped.
#[derive(Debug)]
#[allow(dead_code)]
pub struct FileDialogRegistry<T> {
    handles: Mutex<Vec<FileDialogHandle<T>>>,
}

impl<T> Default for FileDialogRegistry<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl<T> FileDialogRegistry<T> {
    pub fn new() -> Self {
        Self {
            handles: Mutex::new(Vec::new()),
        }
    }

    /// Registers a handle for lifecycle-scoped cancellation.
    pub fn register(&self, handle: &FileDialogHandle<T>) {
        if handle.is_cancelled() || handle.is_completed() {
            return;
        }
        let mut guard = self
            .handles
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.retain(|h| !h.is_cancelled() && !h.is_completed());
        guard.push(handle.clone());
    }

    /// Drops already completed or cancelled handles from the registry.
    pub fn prune(&self) {
        let mut guard = self
            .handles
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.retain(|h| !h.is_cancelled() && !h.is_completed());
    }

    /// Number of currently tracked handles.
    pub fn len(&self) -> usize {
        self.handles
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .len()
    }

    /// True if no handles are currently tracked.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Cancels all tracked handles and clears the registry, returning how many were cancelled.
    pub fn cancel_all(&self) -> usize {
        let pending = {
            let mut guard = self
                .handles
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            std::mem::take(&mut *guard)
        };
        let count = pending.len();
        for handle in pending {
            handle.cancel();
        }
        count
    }
}

impl<T> Drop for FileDialogRegistry<T> {
    fn drop(&mut self) {
        let _ = self.cancel_all();
    }
}

const DIALOG_RESULT_PREFIX: &str = "\x1e__ame_dialog_result__:";

#[derive(Serialize, Deserialize)]
struct DialogResultEnvelope {
    id: String,
    outcome: DialogOutcome,
}

pub(crate) fn encode_dialog_result_message(id: &str, outcome: &DialogOutcome) -> Option<String> {
    let json = serde_json::to_string(&DialogResultEnvelope {
        id: id.to_owned(),
        outcome: outcome.clone(),
    })
    .ok()?;
    Some(format!("{DIALOG_RESULT_PREFIX}{json}"))
}

pub(crate) fn decode_dialog_result_message(message: &str) -> Option<(String, DialogOutcome)> {
    let payload = message.strip_prefix(DIALOG_RESULT_PREFIX)?;
    let env: DialogResultEnvelope = serde_json::from_str(payload).ok()?;
    Some((env.id, env.outcome))
}

fn outcome_from_single(result: Result<Option<PathBuf>, String>) -> DialogOutcome {
    match result {
        Ok(Some(path)) => DialogOutcome::Picked(path),
        Ok(None) => DialogOutcome::Cancelled,
        Err(error) => DialogOutcome::Error(error),
    }
}

fn outcome_from_multiple(result: Result<Vec<PathBuf>, String>) -> DialogOutcome {
    match result {
        Ok(paths) if paths.is_empty() => DialogOutcome::Cancelled,
        Ok(paths) => DialogOutcome::PickedMultiple(paths),
        Err(error) => DialogOutcome::Error(error),
    }
}

impl NativeFileDialog {
    #[cfg(target_arch = "wasm32")]
    fn spawn_handle<F>(fut: F) -> FileDialogHandle<DialogOutcome>
    where
        F: std::future::Future<Output = DialogOutcome> + 'static,
    {
        let handle = FileDialogHandle::new();
        let tx = handle.clone();
        wasm_bindgen_futures::spawn_local(async move {
            tx.push(fut.await);
        });
        handle
    }

    #[cfg(target_arch = "wasm32")]
    fn spawn_ui<F>(id: impl Into<String>, sender: &crate::app::AppEventSender, fut: F)
    where
        F: std::future::Future<Output = DialogOutcome> + 'static,
    {
        let id = id.into();
        let sender = sender.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = fut.await;
            if let Some(msg) = encode_dialog_result_message(&id, &outcome) {
                let _ = sender.send(msg);
            }
        });
    }

    #[cfg(target_arch = "wasm32")]
    async fn resolve_pick_file_wasm(self) -> DialogOutcome {
        if let Some(path) = super::test_hooks::take_file() {
            return DialogOutcome::Picked(path);
        }
        if let Some(res) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.pick_file(&self))
        {
            return outcome_from_single(res);
        }
        outcome_from_single(super::mobile_and_wasm_dialogs::wasm::pick_file_async(&self).await)
    }

    #[cfg(target_arch = "wasm32")]
    async fn resolve_pick_files_wasm(self) -> DialogOutcome {
        if let Some(path) = super::test_hooks::take_file() {
            return DialogOutcome::PickedMultiple(vec![path]);
        }
        if let Some(res) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.pick_files(&self))
        {
            return outcome_from_multiple(res);
        }
        outcome_from_multiple(super::mobile_and_wasm_dialogs::wasm::pick_files_async(&self).await)
    }

    #[cfg(target_arch = "wasm32")]
    async fn resolve_save_file_wasm(self) -> DialogOutcome {
        if let Some(path) = super::test_hooks::take_save() {
            return DialogOutcome::Picked(path);
        }
        if let Some(res) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.save_file(&self))
        {
            return outcome_from_single(res);
        }
        outcome_from_single(super::mobile_and_wasm_dialogs::wasm::save_file_async(&self).await)
    }

    #[cfg(target_arch = "wasm32")]
    async fn resolve_pick_folder_wasm(self) -> DialogOutcome {
        if let Some(path) = super::test_hooks::take_folder() {
            return DialogOutcome::Picked(path);
        }
        if let Some(res) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.pick_folder(&self))
        {
            return outcome_from_single(res);
        }
        outcome_from_single(super::mobile_and_wasm_dialogs::wasm::pick_folder_async(&self).await)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_native_handle(
        run: impl FnOnce() -> DialogOutcome + Send + 'static,
    ) -> FileDialogHandle<DialogOutcome> {
        let handle = FileDialogHandle::new();
        let Some(guard) =
            super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire(
            )
        else {
            handle.push(DialogOutcome::Cancelled);
            return handle;
        };
        let tx = handle.clone();
        std::thread::spawn(move || {
            let _guard = guard;
            tx.push(run());
        });
        handle
    }

    /// Spawns a file-picker dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn pick_file_handle(self) -> FileDialogHandle<DialogOutcome> {
        #[cfg(target_arch = "wasm32")]
        {
            Self::spawn_handle(self.resolve_pick_file_wasm())
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_handle(move || outcome_from_single(self.pick_file_result()))
    }

    /// Spawns a multi-file-picker dialog and returns a queue-backed handle to poll on the UI thread (#127).
    pub fn pick_files_handle(self) -> FileDialogHandle<DialogOutcome> {
        #[cfg(target_arch = "wasm32")]
        {
            Self::spawn_handle(self.resolve_pick_files_wasm())
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_handle(move || outcome_from_multiple(self.pick_files_result()))
    }

    /// Spawns a save-file dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn save_file_handle(self) -> FileDialogHandle<DialogOutcome> {
        #[cfg(target_arch = "wasm32")]
        {
            Self::spawn_handle(self.resolve_save_file_wasm())
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_handle(move || outcome_from_single(self.save_file_result()))
    }

    /// Spawns a folder-picker dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn pick_folder_handle(self) -> FileDialogHandle<DialogOutcome> {
        #[cfg(target_arch = "wasm32")]
        {
            Self::spawn_handle(self.resolve_pick_folder_wasm())
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_handle(move || outcome_from_single(self.pick_folder_result()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_native_ui(
        id: impl Into<String>,
        sender: &crate::app::AppEventSender,
        run: impl FnOnce() -> DialogOutcome + Send + 'static,
    ) {
        let id = id.into();
        let Some(_guard) =
            super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire(
            )
        else {
            if let Some(msg) =
                encode_dialog_result_message(&id, &DialogOutcome::Cancelled)
            {
                let _ = sender.send(msg);
            }
            return;
        };
        let sender = sender.clone();
        std::thread::spawn(move || {
            let _guard = _guard;
            let outcome = run();
            if let Some(msg) = encode_dialog_result_message(&id, &outcome) {
                let _ = sender.send(msg);
            }
        });
    }

    /// Spawns a file-picker dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn pick_file_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        #[cfg(target_arch = "wasm32")]
        Self::spawn_ui(id, sender, self.resolve_pick_file_wasm());
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_ui(id, sender, move || {
            outcome_from_single(self.pick_file_result())
        });
    }

    /// Spawns a multi-file-picker dialog and marshals the [`DialogOutcome`] onto the UI event loop (#127).
    pub fn pick_files_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        #[cfg(target_arch = "wasm32")]
        Self::spawn_ui(id, sender, self.resolve_pick_files_wasm());
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_ui(id, sender, move || {
            outcome_from_multiple(self.pick_files_result())
        });
    }

    /// Spawns a save-file dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn save_file_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        #[cfg(target_arch = "wasm32")]
        Self::spawn_ui(id, sender, self.resolve_save_file_wasm());
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_ui(id, sender, move || {
            outcome_from_single(self.save_file_result())
        });
    }

    /// Spawns a folder-picker dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn pick_folder_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        #[cfg(target_arch = "wasm32")]
        Self::spawn_ui(id, sender, self.resolve_pick_folder_wasm());
        #[cfg(not(target_arch = "wasm32"))]
        Self::spawn_native_ui(id, sender, move || {
            outcome_from_single(self.pick_folder_result())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static IN_FLIGHT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn file_dialog_in_flight_guard_blocks_concurrent_launch_and_releases_on_drop() {
        let _guard = IN_FLIGHT_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let first = super::super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire();
        assert!(first.is_some(), "first dialog launch must acquire guard");
        let second = super::super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire();
        assert!(second.is_none(), "concurrent dialog launch must be ignored");
        drop(first);
        let third = super::super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire();
        assert!(third.is_some(), "guard must release when dialog finishes");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn handle_api_respects_the_in_flight_guard() {
        let _serial = IN_FLIGHT_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let held = super::super::scroll_and_dialogs::native_file_dialog_impl::FileDialogInFlightGuard::try_acquire();
        assert!(held.is_some());
        let handle = NativeFileDialog::new().pick_file_handle();
        assert_eq!(
            handle.try_take(),
            Some(DialogOutcome::Cancelled),
            "a concurrent dialog request must complete as cancelled instead of opening"
        );
        drop(held);
    }

    #[test]
    fn handle_tracks_completed_len_and_cancel_suppresses_late_push() {
        let handle: FileDialogHandle<DialogOutcome> = FileDialogHandle::new();
        assert!(!handle.is_completed());
        assert!(!handle.is_cancelled());
        assert_eq!(handle.len(), 0);
        assert!(handle.is_empty());

        handle.push(DialogOutcome::Picked(PathBuf::from("/tmp/a.txt")));
        assert!(handle.is_completed());
        assert_eq!(handle.len(), 1);
        assert_eq!(
            handle.try_take(),
            Some(DialogOutcome::Picked(PathBuf::from("/tmp/a.txt")))
        );
        // Still completed after draining.
        assert!(handle.is_completed());
        assert!(handle.is_empty());
        assert_eq!(handle.len(), 0);

        let cancelled: FileDialogHandle<DialogOutcome> = FileDialogHandle::new();
        cancelled.push(DialogOutcome::Cancelled);
        cancelled.cancel();
        assert!(cancelled.is_cancelled());
        assert!(cancelled.is_empty());
        cancelled.push(DialogOutcome::Picked(PathBuf::from("/tmp/late.txt")));
        assert!(cancelled.is_empty());
    }

    #[test]
    fn registry_skips_cancelled_and_completed_handles() {
        let registry = FileDialogRegistry::<DialogOutcome>::new();
        let cancelled = FileDialogHandle::<DialogOutcome>::new();
        cancelled.cancel();
        registry.register(&cancelled);
        assert!(registry.is_empty());

        let completed = FileDialogHandle::<DialogOutcome>::new();
        completed.push(DialogOutcome::Cancelled);
        registry.register(&completed);
        assert!(registry.is_empty());

        let pending = FileDialogHandle::<DialogOutcome>::new();
        registry.register(&pending);
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.cancel_all(), 1);
        assert!(pending.is_cancelled());
    }

    #[test]
    fn outcome_helpers_emit_error_and_picked_multiple() {
        assert_eq!(
            outcome_from_single(Err("spawn failed".to_owned())),
            DialogOutcome::Error("spawn failed".to_owned())
        );
        assert_eq!(
            outcome_from_multiple(Ok(vec![
                PathBuf::from("/tmp/1.wav"),
                PathBuf::from("/tmp/2.wav")
            ])),
            DialogOutcome::PickedMultiple(vec![
                PathBuf::from("/tmp/1.wav"),
                PathBuf::from("/tmp/2.wav")
            ])
        );
        assert_eq!(outcome_from_multiple(Ok(vec![])), DialogOutcome::Cancelled);
    }
}

#[cfg(test)]
mod android_cancel_tests {
    use super::*;
    use crate::platform::mobile_and_wasm_dialogs::{
        allocate_android_request_code, register_pending_android_dialog,
    };

    #[test]
    fn file_dialog_handle_cancel_wakes_bound_android_request() {
        let code = allocate_android_request_code();
        let slot = register_pending_android_dialog(code);
        let handle = FileDialogHandle::<DialogOutcome>::new();
        handle.bind_android_request_code(code);
        assert_eq!(handle.android_request_code(), Some(code));
        handle.cancel();
        assert!(handle.is_cancelled());
        assert_eq!(handle.android_request_code(), None);
        assert_eq!(*slot.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
        handle.cancel();
    }

    #[test]
    fn bind_after_cancel_immediately_cancels_android_request() {
        let code = allocate_android_request_code();
        let slot = register_pending_android_dialog(code);
        let handle = FileDialogHandle::<DialogOutcome>::new();
        handle.cancel();
        handle.bind_android_request_code(code);
        assert_eq!(handle.android_request_code(), None);
        assert_eq!(*slot.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
    }

    #[test]
    fn cancel_guard_cancels_on_drop_and_respects_disarm() {
        let code_drop = allocate_android_request_code();
        let slot_drop = register_pending_android_dialog(code_drop);
        let handle_drop = FileDialogHandle::<DialogOutcome>::new();
        handle_drop.bind_android_request_code(code_drop);
        {
            let _guard = handle_drop.cancel_on_drop();
        }
        assert!(handle_drop.is_cancelled());
        assert_eq!(handle_drop.android_request_code(), None);
        assert_eq!(*slot_drop.0.lock().unwrap(), Some(DialogOutcome::Cancelled));

        let code_keep = allocate_android_request_code();
        let slot_keep = register_pending_android_dialog(code_keep);
        let handle_keep = FileDialogHandle::<DialogOutcome>::new();
        handle_keep.bind_android_request_code(code_keep);
        {
            let guard = handle_keep.cancel_on_drop();
            guard.disarm();
        }
        assert!(!handle_keep.is_cancelled());
        assert_eq!(handle_keep.android_request_code(), Some(code_keep));
        assert_eq!(*slot_keep.0.lock().unwrap(), None);
        handle_keep.cancel();
    }

    #[test]
    fn cancel_guard_cancel_now_is_immediate_and_idempotent() {
        let code = allocate_android_request_code();
        let slot = register_pending_android_dialog(code);
        let handle = FileDialogHandle::<DialogOutcome>::new();
        handle.bind_android_request_code(code);
        let guard = handle.cancel_on_drop();
        assert!(guard.is_armed());
        guard.cancel_now();
        assert!(handle.is_cancelled());
        assert_eq!(handle.android_request_code(), None);
        assert_eq!(*slot.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
    }

    #[test]
    fn registry_handles_two_simultaneous_requests_late_results_and_drop() {
        let registry = FileDialogRegistry::<DialogOutcome>::new();
        let code_a = allocate_android_request_code();
        let code_b = allocate_android_request_code();
        let slot_a = register_pending_android_dialog(code_a);
        let slot_b = register_pending_android_dialog(code_b);

        let handle_a = FileDialogHandle::<DialogOutcome>::new();
        handle_a.bind_android_request_code(code_a);
        let handle_b = FileDialogHandle::<DialogOutcome>::new();
        handle_b.bind_android_request_code(code_b);

        registry.register(&handle_a);
        registry.register(&handle_b);
        assert_eq!(registry.len(), 2);

        // Completing A leaves B pending; pruning removes only A.
        handle_a.push(DialogOutcome::Picked(PathBuf::from("/tmp/a.txt")));
        registry.prune();
        assert_eq!(registry.len(), 1);
        assert!(!handle_b.is_cancelled());

        // Dropping registry simulates host destruction before B completes.
        drop(registry);
        assert!(handle_b.is_cancelled());
        assert_eq!(handle_b.android_request_code(), None);
        assert_eq!(*slot_b.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
        // Late callback on B is ignored.
        handle_b.push(DialogOutcome::Picked(PathBuf::from("/tmp/late_b.txt")));
        assert!(handle_b.is_empty());
        // A remains completed and untouched.
        assert_eq!(
            handle_a.try_take(),
            Some(DialogOutcome::Picked(PathBuf::from("/tmp/a.txt")))
        );
        assert_eq!(*slot_a.0.lock().unwrap(), None);
        handle_a.cancel();
    }
}
