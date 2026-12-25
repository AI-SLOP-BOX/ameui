//! GPU `device_lost` / `SurfaceError::Lost` recovery state and policy (#956).
//!
//! Tracks surface/device loss events and determines whether the renderer should
//! reconfigure the swapchain, recreate the GPU device, or escalate to a
//! software fallback / app notification.

/// Reason a presentation or GPU operation reported a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuLossKind {
    /// Swapchain became outdated (resize, scale change, display mode switch).
    SurfaceOutdated,
    /// Swapchain surface was lost and must be reconfigured.
    SurfaceLost,
    /// Logical GPU device was lost (driver reset, TDR, sleep/wake).
    DeviceLost,
}

/// Recovery action recommended for a given loss event and retry count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuRecoveryAction {
    /// Reconfigure the existing surface in place.
    ReconfigureSurface,
    /// Recreate the GPU device and swapchain.
    RecreateDevice,
    /// Stop retrying and notify the app / switch to software fallback.
    NotifyFallback,
}

/// Tracks consecutive GPU loss occurrences and decides the next recovery step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuRecoveryTracker {
    consecutive_surface_losses: u32,
    consecutive_device_losses: u32,
    max_surface_retries: u32,
    max_device_retries: u32,
}

impl Default for GpuRecoveryTracker {
    fn default() -> Self {
        Self::new(3, 2)
    }
}

impl GpuRecoveryTracker {
    /// Create a recovery tracker with explicit retry budgets.
    pub const fn new(max_surface_retries: u32, max_device_retries: u32) -> Self {
        Self {
            consecutive_surface_losses: 0,
            consecutive_device_losses: 0,
            max_surface_retries,
            max_device_retries,
        }
    }

    /// Record a loss event and return the recommended recovery action.
    pub fn record_loss(&mut self, kind: GpuLossKind) -> GpuRecoveryAction {
        match kind {
            GpuLossKind::SurfaceOutdated => GpuRecoveryAction::ReconfigureSurface,
            GpuLossKind::SurfaceLost => {
                self.consecutive_surface_losses = self.consecutive_surface_losses.saturating_add(1);
                if self.consecutive_surface_losses <= self.max_surface_retries {
                    GpuRecoveryAction::ReconfigureSurface
                } else {
                    GpuRecoveryAction::NotifyFallback
                }
            }
            GpuLossKind::DeviceLost => {
                self.consecutive_device_losses = self.consecutive_device_losses.saturating_add(1);
                if self.consecutive_device_losses <= self.max_device_retries {
                    GpuRecoveryAction::RecreateDevice
                } else {
                    GpuRecoveryAction::NotifyFallback
                }
            }
        }
    }

    /// Reset consecutive retry counters after a successfully presented frame.
    pub fn record_present_ok(&mut self) {
        self.consecutive_surface_losses = 0;
        self.consecutive_device_losses = 0;
    }

    /// Current count of consecutive `SurfaceLost` events.
    pub const fn consecutive_surface_losses(self) -> u32 {
        self.consecutive_surface_losses
    }

    /// Current count of consecutive `DeviceLost` events.
    pub const fn consecutive_device_losses(self) -> u32 {
        self.consecutive_device_losses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_tracker_escalates_and_resets_on_present_ok() {
        let mut tracker = GpuRecoveryTracker::new(2, 1);

        assert_eq!(
            tracker.record_loss(GpuLossKind::SurfaceOutdated),
            GpuRecoveryAction::ReconfigureSurface
        );
        assert_eq!(tracker.consecutive_surface_losses(), 0);

        assert_eq!(
            tracker.record_loss(GpuLossKind::SurfaceLost),
            GpuRecoveryAction::ReconfigureSurface
        );
        assert_eq!(
            tracker.record_loss(GpuLossKind::SurfaceLost),
            GpuRecoveryAction::ReconfigureSurface
        );
        assert_eq!(
            tracker.record_loss(GpuLossKind::SurfaceLost),
            GpuRecoveryAction::NotifyFallback
        );

        tracker.record_present_ok();
        assert_eq!(tracker.consecutive_surface_losses(), 0);
        assert_eq!(
            tracker.record_loss(GpuLossKind::DeviceLost),
            GpuRecoveryAction::RecreateDevice
        );
        assert_eq!(
            tracker.record_loss(GpuLossKind::DeviceLost),
            GpuRecoveryAction::NotifyFallback
        );
    }
}
