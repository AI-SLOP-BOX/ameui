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

/// Compute topology change events between `previous` and `current` display lists.
pub fn diff_displays(
    previous: &[DisplaySnapshot],
    current: &[DisplaySnapshot],
) -> Vec<DisplayChangeEvent> {
    let mut events = Vec::new();
    for old in previous {
        if let Some(new) = current.iter().find(|d| d.id == old.id) {
            if new != old {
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
        assert!(matches!(&events[1], DisplayChangeEvent::Removed(id) if id == "ext"));
        assert!(matches!(&events[2], DisplayChangeEvent::Added(d) if d.id == "dock"));
    }
}
