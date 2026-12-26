//! Monitor hotplug and display-configuration-changed event model (#948).
//!
//! Diffs successive display lists to emit structured `DisplayChangeEvent`
//! records (`Added`, `Removed`, `Reconfigured`) so multi-monitor apps can
//! refresh monitor pickers and clamp floating windows.

/// Minimal metadata snapshot describing a connected display.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplaySnapshot {
    /// Stable host display identifier.
    pub id: String,
    /// Origin X in virtual desktop coordinates (logical pixels).
    pub origin_x: i32,
    /// Origin Y in virtual desktop coordinates (logical pixels).
    pub origin_y: i32,
    /// Logical width in pixels.
    pub width: u32,
    /// Logical height in pixels.
    pub height: u32,
    /// HiDPI scale factor.
    pub scale_factor: f32,
}

impl DisplaySnapshot {
    /// Compares two snapshots for configuration equivalence, treating
    /// identical `NaN` bit patterns as unchanged to avoid spurious
    /// `Reconfigured` events during polling.
    #[must_use]
    pub fn same_config(&self, other: &Self) -> bool {
        self.id == other.id
            && self.origin_x == other.origin_x
            && self.origin_y == other.origin_y
            && self.width == other.width
            && self.height == other.height
            && (self.scale_factor == other.scale_factor
                || (self.scale_factor.is_nan() && other.scale_factor.is_nan()))
    }
}

/// Event emitted when the connected display topology changes.
#[derive(Debug, Clone, PartialEq)]
pub enum DisplayChangeEvent {
    Added(DisplaySnapshot),
    Removed(String),
    Reconfigured {
        previous: DisplaySnapshot,
        current: DisplaySnapshot,
    },
}

impl DisplayChangeEvent {
    /// Returns the identifier of the affected display.
    #[must_use]
    pub fn display_id(&self) -> &str {
        match self {
            Self::Added(snapshot) => &snapshot.id,
            Self::Removed(id) => id,
            Self::Reconfigured { current, .. } => &current.id,
        }
    }

    /// Returns `true` when a monitor was connected or disconnected (as opposed
    /// to only changing geometry or scale factor).
    #[must_use]
    pub const fn is_topology_change(&self) -> bool {
        matches!(self, Self::Added(_) | Self::Removed(_))
    }
}

/// Stateful tracker that remembers the previous display snapshot list and emits
/// structured change events on each update (#948).
#[derive(Debug, Clone, Default)]
pub struct DisplayTopologyTracker {
    snapshots: Vec<DisplaySnapshot>,
}

impl DisplayTopologyTracker {
    /// Creates an empty topology tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            snapshots: Vec::new(),
        }
    }

    /// Replaces the stored snapshot list with `current` and returns the
    /// computed change events relative to the previous state.
    pub fn update(&mut self, current: Vec<DisplaySnapshot>) -> Vec<DisplayChangeEvent> {
        let events = diff_displays(&self.snapshots, &current);
        self.snapshots = current;
        events
    }

    /// Returns the most recently observed display snapshots.
    #[must_use]
    pub fn snapshots(&self) -> &[DisplaySnapshot] {
        &self.snapshots
    }

    /// Looks up a connected display by its identifier.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&DisplaySnapshot> {
        self.snapshots.iter().find(|snapshot| snapshot.id == id)
    }

    /// Returns the first display snapshot (typically the primary display).
    #[must_use]
    pub fn primary(&self) -> Option<&DisplaySnapshot> {
        self.snapshots.first()
    }
}

/// Compute topology change events between `previous` and `current` display lists.
pub fn diff_displays(
    previous: &[DisplaySnapshot],
    current: &[DisplaySnapshot],
) -> Vec<DisplayChangeEvent> {
    let mut events = Vec::new();
    for old in previous {
        if let Some(new) = current.iter().find(|d| d.id == old.id) {
            if !new.same_config(old) {
                events.push(DisplayChangeEvent::Reconfigured {
                    previous: old.clone(),
                    current: new.clone(),
                });
            }
        } else {
            events.push(DisplayChangeEvent::Removed(old.id.clone()));
        }
    }
    for new in current {
        if !previous.iter().any(|d| d.id == new.id) {
            events.push(DisplayChangeEvent::Added(new.clone()));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disp(id: &str, width: u32, scale: f32) -> DisplaySnapshot {
        DisplaySnapshot {
            id: id.to_owned(),
            origin_x: 0,
            origin_y: 0,
            width,
            height: 1080,
            scale_factor: scale,
        }
    }

    #[test]
    fn diffs_added_removed_and_reconfigured_displays() {
        let prev = vec![disp("main", 1920, 1.0), disp("ext", 2560, 1.0)];
        let curr = vec![disp("main", 1920, 2.0), disp("dock", 3840, 2.0)];
        let events = diff_displays(&prev, &curr);
        assert_eq!(events.len(), 3);
        assert!(matches!(
            &events[0],
            DisplayChangeEvent::Reconfigured { current, .. } if current.id == "main" && current.scale_factor == 2.0
        ));
        assert_eq!(events[0].display_id(), "main");
        assert!(!events[0].is_topology_change());
        assert!(matches!(&events[1], DisplayChangeEvent::Removed(id) if id == "ext"));
        assert!(events[1].is_topology_change());
        assert!(matches!(&events[2], DisplayChangeEvent::Added(d) if d.id == "dock"));
        assert!(events[2].is_topology_change());
    }

    #[test]
    fn treats_repeated_nan_scale_as_unchanged() {
        let prev = vec![disp("main", 1920, f32::NAN)];
        let curr = vec![disp("main", 1920, f32::NAN)];
        assert!(diff_displays(&prev, &curr).is_empty());
    }

    #[test]
    fn tracker_remembers_state_and_supports_lookup() {
        let mut tracker = DisplayTopologyTracker::new();
        assert_eq!(tracker.primary(), None);

        let initial = tracker.update(vec![disp("main", 1920, 1.0)]);
        assert_eq!(initial.len(), 1);
        assert!(matches!(&initial[0], DisplayChangeEvent::Added(d) if d.id == "main"));
        assert_eq!(tracker.primary().map(|d| d.id.as_str()), Some("main"));
        assert!(tracker.find("main").is_some());
        assert!(tracker.find("missing").is_none());

        assert!(tracker.update(vec![disp("main", 1920, 1.0)]).is_empty());
        assert_eq!(tracker.snapshots().len(), 1);
    }
}
