//! Wayland fractional scaling (`wp-fractional-scale-v1`) math helpers (#961).
//!
//! Wayland reports preferred fractional scales in units of `1/120` (e.g.
//! `150` = `1.25x`, `180` = `1.5x`, `210` = `1.75x`, `240` = `2.0x`). These
//! helpers convert cleanly to logical scale factors and physical buffer sizes.

/// Convert a Wayland `wp-fractional-scale-v1` preferred scale (numerator over `120`)
/// into a positive floating-point scale factor. Rejects `0` as `None`.
pub fn wp_fractional_scale_to_factor(scale_120: u32) -> Option<f64> {
    (scale_120 > 0).then(|| f64::from(scale_120) / 120.0)
}

/// Convert a Wayland `1/120` scale value into a scale factor, defaulting `0` to `1.0`.
#[must_use]
pub fn effective_scale_120(scale_120: u32) -> f64 {
    wp_fractional_scale_to_factor(scale_120).unwrap_or(1.0)
}

/// Convert a floating-point scale factor back into Wayland `1/120` units.
///
/// Returns `None` for non-finite or non-positive values.
#[must_use]
pub fn factor_to_wp_fractional_scale(scale_factor: f64) -> Option<u32> {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return None;
    }
    let scaled = (scale_factor * 120.0)
        .round()
        .clamp(1.0, f64::from(u32::MAX));
    Some(scaled as u32)
}

/// Convert a logical pixel size into a physical backing buffer size using a
/// fractional scale factor (clamping invalid/non-positive inputs safely to `1.0`).
pub fn physical_size_for_fractional_scale(
    logical_width: u32,
    logical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let w = (f64::from(logical_width) * scale).round().max(0.0);
    let h = (f64::from(logical_height) * scale).round().max(0.0);
    (
        w.min(f64::from(u32::MAX)) as u32,
        h.min(f64::from(u32::MAX)) as u32,
    )
}

/// Convert a physical backing buffer size into a logical pixel size using a
/// fractional scale factor (clamping invalid/non-positive inputs safely to `1.0`).
#[must_use]
pub fn logical_size_for_fractional_scale(
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let w = (f64::from(physical_width) / scale).round().max(0.0);
    let h = (f64::from(physical_height) / scale).round().max(0.0);
    (
        w.min(f64::from(u32::MAX)) as u32,
        h.min(f64::from(u32::MAX)) as u32,
    )
}

/// Returns `true` when `scale_factor` represents a non-integer fractional scale.
pub fn is_fractional_scale(scale_factor: f64) -> bool {
    scale_factor.is_finite()
        && scale_factor > 0.0
        && (scale_factor - scale_factor.round()).abs() > 1e-4
}

/// Sanitizes a host-reported scale factor, falling back to `1.0` for
/// non-finite, zero, or negative values.
#[must_use]
pub fn sanitize_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

/// Per-monitor scale observation used to detect mixed-DPI transitions.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorScaleSnapshot {
    pub monitor_id: String,
    pub scale_factor: f64,
    pub logical_width: u32,
    pub logical_height: u32,
}

impl MonitorScaleSnapshot {
    /// Creates a sanitized snapshot.
    #[must_use]
    pub fn new(
        monitor_id: impl Into<String>,
        scale_factor: f64,
        logical_width: u32,
        logical_height: u32,
    ) -> Self {
        Self {
            monitor_id: monitor_id.into(),
            scale_factor: sanitize_scale_factor(scale_factor),
            logical_width,
            logical_height,
        }
    }
}

/// Event emitted when a window enters, leaves, or changes scale on a monitor.
#[derive(Clone, Debug, PartialEq)]
pub enum MonitorScaleEvent {
    Entered {
        monitor_id: String,
        scale_factor: f64,
    },
    Left {
        monitor_id: String,
    },
    ScaleChanged {
        monitor_id: String,
        previous: f64,
        current: f64,
    },
}

impl MonitorScaleEvent {
    /// Returns `true` when layout caches must be invalidated.
    #[must_use]
    pub const fn invalidates_layout(&self) -> bool {
        true
    }

    /// Returns `true` when text raster caches must be invalidated (any scale change).
    #[must_use]
    pub const fn invalidates_text_rasters(&self) -> bool {
        true
    }
}

/// Tracks the active monitor and per-monitor scale factors, advancing
/// generations so layout and text raster caches can be invalidated.
#[derive(Clone, Debug, Default)]
pub struct MonitorScaleTracker {
    active_monitor: Option<String>,
    scales: std::collections::BTreeMap<String, f64>,
    layout_generation: u64,
    text_raster_generation: u64,
}

impl MonitorScaleTracker {
    /// Creates an empty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the active monitor identifier, if any.
    #[must_use]
    pub fn active_monitor(&self) -> Option<&str> {
        self.active_monitor.as_deref()
    }

    /// Returns the known scale factor for a monitor, defaulting to `1.0`.
    #[must_use]
    pub fn scale_factor(&self, monitor_id: &str) -> Option<f64> {
        self.scales.get(monitor_id).copied()
    }

    /// Returns the current layout generation.
    #[must_use]
    pub const fn layout_generation(&self) -> u64 {
        self.layout_generation
    }

    /// Returns the current text raster generation.
    #[must_use]
    pub const fn text_raster_generation(&self) -> u64 {
        self.text_raster_generation
    }

    /// Reconciles the connected monitor list, emitting events for scale
    /// changes, additions, and removals.
    pub fn update_monitors(&mut self, monitors: &[MonitorScaleSnapshot]) -> Vec<MonitorScaleEvent> {
        let mut events = Vec::new();
        let mut next = std::collections::BTreeMap::new();
        for monitor in monitors {
            let scale = sanitize_scale_factor(monitor.scale_factor);
            match self.scales.get(&monitor.monitor_id) {
                Some(previous) if (*previous - scale).abs() > 1e-6 => {
                    events.push(MonitorScaleEvent::ScaleChanged {
                        monitor_id: monitor.monitor_id.clone(),
                        previous: *previous,
                        current: scale,
                    });
                }
                None => {
                    events.push(MonitorScaleEvent::Entered {
                        monitor_id: monitor.monitor_id.clone(),
                        scale_factor: scale,
                    });
                }
                Some(_) => {}
            }
            next.insert(monitor.monitor_id.clone(), scale);
        }
        for id in self.scales.keys() {
            if !next.contains_key(id) {
                events.push(MonitorScaleEvent::Left {
                    monitor_id: id.clone(),
                });
            }
        }
        self.scales = next;
        self.bump_generations(&events);
        events
    }

    /// Updates the active monitor when a window moves between displays.
    pub fn enter_monitor(&mut self, monitor: MonitorScaleSnapshot) -> Vec<MonitorScaleEvent> {
        let scale = sanitize_scale_factor(monitor.scale_factor);
        let mut events = Vec::new();
        if let Some(previous_id) = self.active_monitor.clone()
            && previous_id != monitor.monitor_id
        {
            events.push(MonitorScaleEvent::Left {
                monitor_id: previous_id,
            });
        }
        match self.scales.get(&monitor.monitor_id) {
            Some(previous) if (*previous - scale).abs() > 1e-6 => {
                events.push(MonitorScaleEvent::ScaleChanged {
                    monitor_id: monitor.monitor_id.clone(),
                    previous: *previous,
                    current: scale,
                });
            }
            None => events.push(MonitorScaleEvent::Entered {
                monitor_id: monitor.monitor_id.clone(),
                scale_factor: scale,
            }),
            Some(_) => {}
        }
        self.scales.insert(monitor.monitor_id.clone(), scale);
        self.active_monitor = Some(monitor.monitor_id);
        self.bump_generations(&events);
        events
    }

    /// Clears the active monitor when a window leaves all displays.
    pub fn leave_active_monitor(&mut self) -> Option<MonitorScaleEvent> {
        let monitor_id = self.active_monitor.take()?;
        self.layout_generation = self.layout_generation.wrapping_add(1);
        self.text_raster_generation = self.text_raster_generation.wrapping_add(1);
        Some(MonitorScaleEvent::Left { monitor_id })
    }

    fn bump_generations(&mut self, events: &[MonitorScaleEvent]) {
        if !events.is_empty() {
            self.layout_generation = self.layout_generation.wrapping_add(1);
            self.text_raster_generation = self.text_raster_generation.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_wayland_120ths_and_computes_physical_sizes() {
        assert_eq!(wp_fractional_scale_to_factor(0), None);
        assert_eq!(effective_scale_120(0), 1.0);
        let s125 = wp_fractional_scale_to_factor(150).unwrap();
        let s150 = wp_fractional_scale_to_factor(180).unwrap();
        let s200 = wp_fractional_scale_to_factor(240).unwrap();
        assert!((s125 - 1.25).abs() < 1e-9);
        assert_eq!(factor_to_wp_fractional_scale(1.25), Some(150));
        assert_eq!(factor_to_wp_fractional_scale(0.0), None);
        assert_eq!(factor_to_wp_fractional_scale(f64::NAN), None);
        assert!(is_fractional_scale(s125));
        assert!(is_fractional_scale(s150));
        assert!(!is_fractional_scale(s200));
        assert_eq!(
            physical_size_for_fractional_scale(1000, 800, s125),
            (1250, 1000)
        );
        assert_eq!(
            logical_size_for_fractional_scale(1250, 1000, s125),
            (1000, 800)
        );
        assert_eq!(
            physical_size_for_fractional_scale(1000, 800, f64::NAN),
            (1000, 800)
        );
        assert_eq!(
            logical_size_for_fractional_scale(1250, 1000, -2.0),
            (1250, 1000)
        );
    }

    #[test]
    fn handles_mixed_1x_2x_monitors_and_runtime_scale_changes() {
        let mut tracker = MonitorScaleTracker::new();
        assert_eq!(tracker.scale_factor("builtin"), None);
        assert_eq!(tracker.layout_generation(), 0);

        let monitors = vec![
            MonitorScaleSnapshot::new("builtin", 2.0, 1440, 900),
            MonitorScaleSnapshot::new("external", 1.0, 1920, 1080),
        ];
        let events = tracker.update_monitors(&monitors);
        assert_eq!(events.len(), 2);
        assert!(
            events
                .iter()
                .all(|event| matches!(event, MonitorScaleEvent::Entered { .. }))
        );
        assert_eq!(tracker.scale_factor("builtin"), Some(2.0));
        assert_eq!(tracker.scale_factor("external"), Some(1.0));
        assert_eq!(tracker.layout_generation(), 1);
        assert_eq!(tracker.text_raster_generation(), 1);

        // No changes -> no events and no generation bumps.
        assert!(tracker.update_monitors(&monitors).is_empty());
        assert_eq!(tracker.layout_generation(), 1);

        // Mark the builtin panel as active, then move the window to the 1x
        // external display; leaving the 2x panel emits a Left event and bumps
        // generations.
        assert!(
            tracker
                .enter_monitor(MonitorScaleSnapshot::new("builtin", 2.0, 1440, 900))
                .is_empty()
        );
        let moved = tracker.enter_monitor(MonitorScaleSnapshot::new("external", 1.0, 1920, 1080));
        assert_eq!(tracker.active_monitor(), Some("external"));
        assert!(moved
            .iter()
            .any(|event| matches!(event, MonitorScaleEvent::Left { monitor_id } if monitor_id == "builtin")));
        assert_eq!(tracker.layout_generation(), 2);
        assert_eq!(tracker.text_raster_generation(), 2);

        // Runtime DPI change on the active display invalidates both caches.
        let rescaled = MonitorScaleSnapshot::new("builtin", 1.5, 1440, 900);
        let changed = tracker.enter_monitor(rescaled);
        assert!(changed.iter().any(|event| matches!(
            event,
            MonitorScaleEvent::ScaleChanged { previous, current, .. }
                if (*previous - 2.0).abs() < 1e-9 && (*current - 1.5).abs() < 1e-9
        )));
        assert_eq!(tracker.scale_factor("builtin"), Some(1.5));
        assert_eq!(tracker.layout_generation(), 3);
        assert_eq!(tracker.text_raster_generation(), 3);

        // Sanitization rejects non-finite and non-positive scales.
        assert_eq!(sanitize_scale_factor(f64::NAN), 1.0);
        assert_eq!(sanitize_scale_factor(0.0), 1.0);
        assert_eq!(sanitize_scale_factor(-2.0), 1.0);
        assert_eq!(sanitize_scale_factor(1.25), 1.25);

        let snapshot = MonitorScaleSnapshot::new("bad", f64::NAN, 100, 100);
        assert_eq!(snapshot.scale_factor, 1.0);

        // Physical buffers differ per monitor scale for the same logical size.
        assert_eq!(
            physical_size_for_fractional_scale(800, 600, 2.0),
            (1600, 1200)
        );
        assert_eq!(
            physical_size_for_fractional_scale(800, 600, 1.0),
            (800, 600)
        );

        let left = tracker.leave_active_monitor();
        assert!(matches!(left, Some(MonitorScaleEvent::Left { .. })));
        assert_eq!(tracker.active_monitor(), None);
        assert_eq!(tracker.leave_active_monitor(), None);
        let removal = tracker.update_monitors(&[]);
        assert_eq!(removal.len(), 2);
        assert!(
            removal
                .iter()
                .all(|event| matches!(event, MonitorScaleEvent::Left { .. }))
        );
    }

    #[test]
    fn dragging_across_1x_125x_150x_200x_monitors_invalidates_text_rasters() {
        let mut tracker = MonitorScaleTracker::new();
        let monitors = vec![
            MonitorScaleSnapshot::new("m100", 1.0, 1920, 1080),
            MonitorScaleSnapshot::new("m125", 1.25, 1536, 960),
            MonitorScaleSnapshot::new("m150", 1.5, 1280, 800),
            MonitorScaleSnapshot::new("m200", 2.0, 1440, 900),
        ];
        let initial = tracker.update_monitors(&monitors);
        assert_eq!(initial.len(), 4);
        assert!(initial.iter().all(|event| event.invalidates_text_rasters()));
        assert!(initial.iter().all(MonitorScaleEvent::invalidates_layout));
        let mut last_raster_generation = tracker.text_raster_generation();

        for monitor in &monitors {
            let events = tracker.enter_monitor(monitor.clone());
            assert_eq!(tracker.active_monitor(), Some(monitor.monitor_id.as_str()));
            assert_eq!(
                tracker.scale_factor(&monitor.monitor_id),
                Some(monitor.scale_factor)
            );
            if monitor.monitor_id != "m100" {
                assert!(
                    events
                        .iter()
                        .any(|event| matches!(event, MonitorScaleEvent::Left { .. })),
                    "moving to {} must leave the previous monitor: {events:?}",
                    monitor.monitor_id
                );
                assert!(
                    tracker.text_raster_generation() > last_raster_generation,
                    "text raster cache must be invalidated when entering {}",
                    monitor.monitor_id
                );
                assert!(events.iter().all(|event| event.invalidates_text_rasters()));
                last_raster_generation = tracker.text_raster_generation();
            }

            // Physical buffers scale with each monitor while logical geometry
            // round-trips back to the original logical size.
            let (pw, ph) = physical_size_for_fractional_scale(800, 600, monitor.scale_factor);
            assert_eq!(
                (pw, ph),
                (
                    (800.0 * monitor.scale_factor).round() as u32,
                    (600.0 * monitor.scale_factor).round() as u32
                )
            );
            assert_eq!(
                logical_size_for_fractional_scale(pw, ph, monitor.scale_factor),
                (800, 600)
            );
        }
    }

    #[test]
    fn ime_and_popover_coordinates_stay_aligned_and_inside_each_monitor_scale() {
        use crate::ime_bridge::{CandidateRect, CompositionState};
        use crate::popover::{Rect, Size, place_popover};

        let state = CompositionState::default();
        for scale in [1.0f64, 1.25, 1.5, 2.0] {
            // Logical viewport -> physical backing surface -> logical viewport.
            let physical = physical_size_for_fractional_scale(800, 600, scale);
            let logical_viewport = logical_size_for_fractional_scale(physical.0, physical.1, scale);
            assert_eq!(logical_viewport, (800, 600));

            // IME candidate rectangle near the bottom-right corner stays inside
            // the logical viewport at every scale, and converting it to
            // physical pixels stays inside the physical surface.
            let candidate: CandidateRect =
                state.candidate_rect_within(770.0, 580.0, 18.0, 24.0, 10.0, 800.0, 600.0);
            assert!(candidate.x >= 0.0 && candidate.x + candidate.width <= 800.0 + 1e-9);
            assert!(candidate.y >= 0.0 && candidate.y + candidate.height <= 600.0 + 1e-9);
            let physical_right = (candidate.x + candidate.width) * scale;
            let physical_bottom = (candidate.y + candidate.height) * scale;
            assert!(physical_right <= f64::from(physical.0) + 1e-6);
            assert!(physical_bottom <= f64::from(physical.1) + 1e-6);

            // A popover anchored to the same caret uses logical coordinates on
            // every monitor, so it flips/clamps identically at each scale.
            let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
            let anchor = Rect::new(candidate.x, candidate.y, 12.0, 18.0);
            let placement = place_popover(anchor, Size::new(240.0, 120.0), viewport);
            assert!(placement.fits_in(viewport), "scale {scale}: {placement:?}");
            assert!(placement.clamped_y || placement.flipped);
        }
    }
}
