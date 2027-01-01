//! Renderer host API for releasing offscreen GPU buffers (REQ-507).
//!
//! Vello/wgpu intermediate textures (scratch render targets, snapshot buffers,
//! glyph atlases) stay resident between frames. When a window is hidden,
//! minimized, or the app is suspended, those buffers must be dropped instead
//! of waiting for the next frame or for process exit.
//!
//! `RenderMemoryHost<T>` is the small host-owned registry for those handles.
//! `T` is the concrete resource type (for example `vello::wgpu::Texture`);
//! registering a handle transfers ownership to the host, and an inactive
//! notification drops every handle immediately, which frees the VRAM. A
//! follow-up active notification does not resurrect anything: hosts recreate
//! buffers lazily on their next paint.
//!
//! The policy and notification handling are GPU-agnostic so tests can use a
//! cheap handle such as `Arc<()>` to prove that handles really are dropped.

use std::collections::HashMap;

/// Lifecycle notification from the native host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowActivity {
    /// Window is visible and receiving frames.
    Active,
    /// Window was hidden (for example by the OS or a tab switch).
    Hidden,
    /// Window was minimized.
    Minimized,
    /// The application lifecycle suspended the window (mobile background).
    Suspended,
}

impl WindowActivity {
    /// Whether this notification should release offscreen buffers. Focus loss
    /// alone is deliberately not enough: a background window may still be
    /// visible and painting.
    pub fn releases_offscreen_buffers(self) -> bool {
        matches!(self, Self::Hidden | Self::Minimized | Self::Suspended)
    }
}

/// Opaque id returned when a buffer is registered, used for explicit release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OffscreenBufferId(u64);

struct OffscreenBuffer<T> {
    #[allow(dead_code)] // diagnostic label, not used on the release path
    label: String,
    bytes: usize,
    // Owned only so that clearing the registry drops the GPU resource; it is
    // never read directly, which is the point of the inactive-release path.
    #[allow(dead_code)]
    handle: T,
}

/// Host-owned registry of byte-counted offscreen resources.
#[derive(Default)]
pub struct RenderMemoryHost<T> {
    buffers: HashMap<OffscreenBufferId, OffscreenBuffer<T>>,
    next_id: u64,
    active: bool,
    released_bytes: usize,
}

impl<T> RenderMemoryHost<T> {
    /// Transfers an offscreen resource to the host. `bytes` is the estimated
    /// VRAM footprint used for diagnostics; the handle itself is what gets
    /// dropped on an inactive notification.
    pub fn register_offscreen(
        &mut self,
        label: impl Into<String>,
        bytes: usize,
        handle: T,
    ) -> OffscreenBufferId {
        self.next_id = self.next_id.wrapping_add(1);
        let id = OffscreenBufferId(self.next_id);
        self.buffers.insert(
            id,
            OffscreenBuffer {
                label: label.into(),
                bytes,
                handle,
            },
        );
        id
    }

    /// Explicitly releases one buffer (for example after a frame that no
    /// longer needs a scratch target). Returns the bytes it accounted for.
    pub fn unregister_offscreen(&mut self, id: OffscreenBufferId) -> Option<usize> {
        let removed = self.buffers.remove(&id)?;
        self.released_bytes = self.released_bytes.saturating_add(removed.bytes);
        Some(removed.bytes)
    }

    /// Feeds a host lifecycle notification into the renderer.
    ///
    /// Hidden / minimized / suspended notifications drop all offscreen
    /// buffers and report the freed byte count; an active notification only
    /// flips the activity flag so the next paint can register fresh buffers.
    pub fn notify(&mut self, activity: WindowActivity) -> usize {
        if activity.releases_offscreen_buffers() {
            self.release_offscreen_buffers()
        } else {
            self.active = activity == WindowActivity::Active;
            0
        }
    }

    /// Drops all retained offscreen handles now and returns the bytes freed.
    /// Idempotent: releasing an already-empty registry frees zero bytes.
    pub fn release_offscreen_buffers(&mut self) -> usize {
        let freed: usize = self
            .buffers
            .values()
            .fold(0usize, |acc, buffer| acc.saturating_add(buffer.bytes));
        self.buffers.clear();
        self.released_bytes = self.released_bytes.saturating_add(freed);
        self.active = false;
        freed
    }

    /// Total VRAM bytes currently retained by registered offscreen buffers.
    pub fn retained_bytes(&self) -> usize {
        self.buffers
            .values()
            .fold(0usize, |acc, buffer| acc.saturating_add(buffer.bytes))
    }

    /// Number of currently retained offscreen buffers.
    pub fn retained_count(&self) -> usize {
        self.buffers.len()
    }

    /// Cumulative bytes released through notifications or explicit removal.
    pub fn released_bytes(&self) -> usize {
        self.released_bytes
    }

    /// Whether the last notification described an active window.
    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Discriminating pin: an inactive notification frees offscreen buffers.
    /// Checking `Arc::strong_count` proves the resource handle is actually
    /// dropped — zeroing only the byte counter would leave the count at 2 and
    /// fail this test.
    #[test]
    fn inactive_notification_releases_offscreen_buffers() {
        let mut host = RenderMemoryHost::<Arc<()>>::default();
        let scratch_token = Arc::new(());
        host.register_offscreen("vello-scratch", 4096, scratch_token.clone());
        host.register_offscreen("glyph-atlas", 2048, Arc::new(()));
        assert_eq!(host.retained_bytes(), 6144);
        assert_eq!(Arc::strong_count(&scratch_token), 2, "host owns the handle");

        let freed = host.notify(WindowActivity::Minimized);
        assert_eq!(freed, 6144, "notification reports the bytes it freed");
        assert_eq!(host.retained_bytes(), 0);
        assert_eq!(host.retained_count(), 0);
        assert_eq!(
            Arc::strong_count(&scratch_token),
            1,
            "inactive notification must drop the offscreen handle"
        );
        assert_eq!(host.released_bytes(), 6144);
        assert!(!host.is_active());

        // Reactivation does not resurrect released buffers, and a second
        // inactive notification is harmless (idempotent release).
        host.notify(WindowActivity::Active);
        assert!(host.is_active());
        assert_eq!(host.retained_bytes(), 0);
        assert_eq!(host.notify(WindowActivity::Hidden), 0);
    }

    #[test]
    fn active_notification_keeps_offscreen_buffers_until_an_inactive_one() {
        let mut host = RenderMemoryHost::<Arc<()>>::default();
        let token = Arc::new(());
        host.register_offscreen("scratch", 1024, token.clone());
        assert_eq!(host.notify(WindowActivity::Active), 0);
        assert_eq!(host.retained_bytes(), 1024);
        assert_eq!(Arc::strong_count(&token), 2);

        // Hidden and suspended are inactive too; explicit removal is bounded.
        assert!(WindowActivity::Hidden.releases_offscreen_buffers());
        assert!(WindowActivity::Suspended.releases_offscreen_buffers());
        assert!(!WindowActivity::Active.releases_offscreen_buffers());
        assert_eq!(host.notify(WindowActivity::Suspended), 1024);
        assert_eq!(Arc::strong_count(&token), 1);
    }
}
