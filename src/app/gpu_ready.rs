//! Shared GPU handle plumbing for REQ-541.
//!
//! Ame creates one wgpu device/queue pair when its native surface is ready.
//! This module turns those borrowed handles into `Arc`s that can be cloned to
//! background worker threads, and delivers them to the app exactly once via
//! [`crate::app::App::on_gpu_ready`].
//!
//! The delivery machinery is generic over the handle types so the once-only
//! wiring and the `Arc` identity guarantee can be pinned in unit tests with
//! `Arc<()>` handles, without requiring a live wgpu adapter in CI. The real
//! runtime path always uses `(Arc<Device>, Arc<Queue>)`.

use std::sync::Arc;

use vello::wgpu::{Device, Queue};

/// A cloneable pair of GPU handles shared between the UI thread and workers.
///
/// `Device` and `Queue` are `Send + Sync` wgpu handles, so cloning these `Arc`s
/// is enough for a background decoder/compositor to submit work on the same
/// GPU without a CPU readback through `map_read`.
#[derive(Clone, Debug)]
pub(crate) struct GpuHandles<D = Device, Q = Queue> {
    pub(crate) device: Arc<D>,
    pub(crate) queue: Arc<Q>,
}

impl<D, Q> GpuHandles<D, Q> {
    pub(crate) fn new(device: Arc<D>, queue: Arc<Q>) -> Self {
        Self { device, queue }
    }

    /// Clone of the exact same device `Arc` (not a fresh wrapper allocation).
    pub(crate) fn device_arc(&self) -> Arc<D> {
        Arc::clone(&self.device)
    }

    /// Clone of the exact same queue `Arc` (not a fresh wrapper allocation).
    pub(crate) fn queue_arc(&self) -> Arc<Q> {
        Arc::clone(&self.queue)
    }
}

/// Internal delivery sink. The blanket implementation below is what routes
/// real GPU handles into `App::on_gpu_ready`; tests can supply their own sink
/// with lightweight handle types.
pub(crate) trait GpuHandleReceiver<D, Q> {
    fn receive_gpu_handles(&mut self, handles: GpuHandles<D, Q>);
}

impl<A: crate::app::App + ?Sized> GpuHandleReceiver<Device, Queue> for A {
    fn receive_gpu_handles(&mut self, handles: GpuHandles<Device, Queue>) {
        self.on_gpu_ready(handles.device_arc(), handles.queue_arc());
    }
}

/// Delivers `handles` once. The `delivered` flag is owned by the caller so the
/// runtime can keep it next to the app instance; a second call is a no-op even
/// if it carries different handles.
pub(crate) fn deliver_once<R, D, Q>(
    receiver: &mut R,
    delivered: &mut bool,
    handles: GpuHandles<D, Q>,
) where
    R: GpuHandleReceiver<D, Q> + ?Sized,
{
    if *delivered {
        return;
    }
    *delivered = true;
    receiver.receive_gpu_handles(handles);
}

/// Builds `Arc<Device>` / `Arc<Queue>` from the runtime's borrowed handles and
/// calls [`crate::app::App::on_gpu_ready`].
///
/// Call this once, immediately after the wgpu device is created (in
/// `AmeApplication::initialize`, after `Engine::new` succeeds). That function
/// early-returns when a window already exists, so the device is created — and
/// this hook delivered — once per runtime. Hosts that suspend/resume or
/// recreate surfaces can use [`GpuReadyNotifier`] instead for strict idempotence.
pub fn notify_gpu_ready<A: crate::app::App + ?Sized>(app: &mut A, device: &Device, queue: &Queue) {
    #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
    let handles = GpuHandles::new(Arc::new(device.clone()), Arc::new(queue.clone()));
    let mut delivered = false;
    deliver_once(app, &mut delivered, handles);
}

/// Stateful, idempotent variant of [`notify_gpu_ready`].
#[derive(Debug, Default)]
pub struct GpuReadyNotifier {
    delivered: bool,
}

impl GpuReadyNotifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Delivers the handles only on the first call.
    pub fn notify<A: crate::app::App + ?Sized>(
        &mut self,
        app: &mut A,
        device: &Device,
        queue: &Queue,
    ) {
        if self.delivered {
            return;
        }
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        let handles = GpuHandles::new(Arc::new(device.clone()), Arc::new(queue.clone()));
        deliver_once(app, &mut self.delivered, handles);
    }

    pub fn is_delivered(&self) -> bool {
        self.delivered
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// Tiny test App: the real wgpu hook records calls; the generic receiver
    /// lets the once-only wiring be exercised with `Arc<()>` handles.
    #[derive(Default)]
    struct TinyApp {
        hook_calls: Cell<usize>,
        receive_calls: Cell<usize>,
        handles: Cell<Option<GpuHandles<u32, u32>>>,
    }

    impl crate::app::App for TinyApp {
        fn on_gpu_ready(&mut self, _device: Arc<Device>, _queue: Arc<Queue>) {
            self.hook_calls.set(self.hook_calls.get() + 1);
        }
    }

    impl GpuHandleReceiver<u32, u32> for TinyApp {
        fn receive_gpu_handles(&mut self, handles: GpuHandles<u32, u32>) {
            self.receive_calls.set(self.receive_calls.get() + 1);
            self.handles.set(Some(handles));
        }
    }

    #[test]
    fn gpu_handles_accessors_return_clones_of_the_same_arcs() {
        let handles = GpuHandles::new(Arc::new(7_u32), Arc::new(9_u32));
        let device_a = handles.device_arc();
        let device_b = handles.device_arc();
        let queue_a = handles.queue_arc();
        let queue_b = handles.queue_arc();

        assert!(Arc::ptr_eq(&device_a, &device_b));
        assert!(Arc::ptr_eq(&queue_a, &queue_b));
        assert_eq!((*device_a, *queue_a), (7, 9));
        // The two handles are distinct allocations, as on the live path.
        assert!(!Arc::ptr_eq(&device_a, &queue_a));
    }

    #[test]
    fn gpu_ready_is_delivered_once_to_tiny_app_with_identical_arcs() {
        let mut app = TinyApp::default();
        let device = Arc::new(11_u32);
        let queue = Arc::new(13_u32);
        let mut delivered = false;

        deliver_once(
            &mut app,
            &mut delivered,
            GpuHandles::new(Arc::clone(&device), Arc::clone(&queue)),
        );
        assert!(delivered);
        assert_eq!(app.receive_calls.get(), 1);
        let got = app.handles.take().expect("handles were delivered");
        assert!(Arc::ptr_eq(&got.device, &device));
        assert!(Arc::ptr_eq(&got.queue, &queue));

        // A repeated notification is ignored, even with different handles.
        deliver_once(
            &mut app,
            &mut delivered,
            GpuHandles::new(Arc::new(99), Arc::new(99)),
        );
        assert_eq!(app.receive_calls.get(), 1);
        assert_eq!(app.hook_calls.get(), 0, "headless pin never needs a GPU");

        // Compile-time check: every App is a receiver for the real Arc types.
        fn assert_real_receiver<A: GpuHandleReceiver<Device, Queue>>() {}
        assert_real_receiver::<TinyApp>();
    }

    #[test]
    fn gpu_ready_notifier_state_machine_is_idempotent() {
        let mut app = TinyApp::default();
        let mut notifier = GpuReadyNotifier::new();
        assert!(!notifier.is_delivered());

        deliver_once(
            &mut app,
            &mut notifier.delivered,
            GpuHandles::new(Arc::new(2), Arc::new(3)),
        );
        assert!(notifier.is_delivered());
        deliver_once(
            &mut app,
            &mut notifier.delivered,
            GpuHandles::new(Arc::new(4), Arc::new(5)),
        );
        assert_eq!(app.receive_calls.get(), 1);
    }
}
