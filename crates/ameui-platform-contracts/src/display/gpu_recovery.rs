//! GPU `device_lost` / `SurfaceError::Lost` recovery state and policy (#956, #1329).
//!
//! Tracks surface/device loss events and device generation numbers so recovery
//! distinguishes reconfiguring a swapchain from acquiring a genuinely new GPU
//! device and rejects stale-handle reuse.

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

/// Error returned when injectable GPU device recovery cannot produce a fresh device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuRecoveryError<E> {
    /// The recovery factory returned the same handle/generation that was just lost.
    StaleDeviceGeneration { generation: u64 },
    /// Acquiring a replacement device or rebuilding caches failed.
    FactoryFailed(E),
}

/// Outcome of executing a recovery step via [`GpuRecoveryTracker::recover_with_factory`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuRecoveryOutcome<T> {
    /// Existing device remains valid; swapchain surface should be reconfigured.
    Reconfigured { generation: u64 },
    /// A new device handle was acquired and generation advanced.
    Recreated {
        old_generation: u64,
        new_generation: u64,
        value: T,
    },
    /// Retry budget exhausted; caller should notify the app or fall back.
    Fallback { generation: u64 },
}

/// Tracks consecutive GPU loss occurrences, retry budgets, and device generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuRecoveryTracker {
    consecutive_surface_losses: u32,
    consecutive_device_losses: u32,
    max_surface_retries: u32,
    max_device_retries: u32,
    device_generation: u64,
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
            device_generation: 1,
        }
    }

    /// Monotonically increasing identifier for the currently active GPU device.
    pub const fn device_generation(self) -> u64 {
        self.device_generation
    }

    /// Whether a cached GPU handle/resource belongs to the active device generation.
    pub const fn is_generation_current(self, generation: u64) -> bool {
        self.device_generation == generation
    }

    /// Advance the active device generation after a genuinely new device is acquired.
    pub fn advance_device_generation(&mut self) -> u64 {
        self.device_generation = self.device_generation.saturating_add(1);
        self.device_generation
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

    /// Execute recovery with an injectable factory that must return a handle
    /// distinct from the lost `current_handle`. Returns `StaleDeviceGeneration`
    /// if the factory merely hands back the lost device identity.
    pub fn recover_with_factory<H, T, E, F>(
        &mut self,
        kind: GpuLossKind,
        current_handle: &H,
        mut factory: F,
    ) -> Result<GpuRecoveryOutcome<T>, GpuRecoveryError<E>>
    where
        H: PartialEq,
        F: FnMut(u64) -> Result<(H, T), E>,
    {
        match self.record_loss(kind) {
            GpuRecoveryAction::ReconfigureSurface => Ok(GpuRecoveryOutcome::Reconfigured {
                generation: self.device_generation,
            }),
            GpuRecoveryAction::NotifyFallback => Ok(GpuRecoveryOutcome::Fallback {
                generation: self.device_generation,
            }),
            GpuRecoveryAction::RecreateDevice => {
                let old_generation = self.device_generation;
                let next_generation = old_generation.saturating_add(1);
                let (new_handle, value) =
                    factory(next_generation).map_err(GpuRecoveryError::FactoryFailed)?;
                if &new_handle == current_handle {
                    return Err(GpuRecoveryError::StaleDeviceGeneration {
                        generation: old_generation,
                    });
                }
                self.device_generation = next_generation;
                Ok(GpuRecoveryOutcome::Recreated {
                    old_generation,
                    new_generation: next_generation,
                    value,
                })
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
        assert_eq!(tracker.device_generation(), 1);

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

    #[test]
    fn recover_with_factory_rejects_stale_device_handle_and_advances_on_new_device() {
        let mut tracker = GpuRecoveryTracker::new(2, 2);
        let stale_handle = 100u64;

        // Returning the same lost device handle must be rejected without advancing generation.
        let rejected = tracker.recover_with_factory(GpuLossKind::DeviceLost, &stale_handle, |_| {
            Ok::<_, &'static str>((stale_handle, "same"))
        });
        assert_eq!(
            rejected,
            Err(GpuRecoveryError::StaleDeviceGeneration { generation: 1 })
        );
        assert_eq!(tracker.device_generation(), 1);
        assert!(tracker.is_generation_current(1));

        // Returning a distinct replacement device handle advances the generation.
        let recreated =
            tracker.recover_with_factory(GpuLossKind::DeviceLost, &stale_handle, |next_gen| {
                Ok::<_, &'static str>((200u64, next_gen))
            });
        assert_eq!(
            recreated,
            Ok(GpuRecoveryOutcome::Recreated {
                old_generation: 1,
                new_generation: 2,
                value: 2,
            })
        );
        assert!(!tracker.is_generation_current(1));
        assert!(tracker.is_generation_current(2));

        // Surface-only loss reconfigures in place without bumping device generation.
        let reconf = tracker.recover_with_factory(GpuLossKind::SurfaceOutdated, &200u64, |_| {
            Ok::<_, &'static str>((300u64, 99u64))
        });
        assert_eq!(
            reconf,
            Ok(GpuRecoveryOutcome::Reconfigured { generation: 2 })
        );

        // Suspend/resume after successful present resets retries while keeping generation monotonic.
        tracker.record_present_ok();
        let after_resume =
            tracker.recover_with_factory(GpuLossKind::DeviceLost, &200u64, |next_gen| {
                Ok::<_, &'static str>((300u64, next_gen))
            });
        assert_eq!(
            after_resume,
            Ok(GpuRecoveryOutcome::Recreated {
                old_generation: 2,
                new_generation: 3,
                value: 3,
            })
        );
    }
}
