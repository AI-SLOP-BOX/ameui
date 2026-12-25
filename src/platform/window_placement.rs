//! Serializable window geometry persistence helper (#945).
//!
//! Captures position, size, maximized state, and last monitor identifier, and
//! clamps restored bounds safely inside an available monitor work area.

/// Saved window placement snapshot across application restarts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub monitor_id: Option<String>,
}

/// Rectangular monitor work area in virtual desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorWorkArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WindowPlacement {
    /// Clamp this placement's size and origin so the entire window stays within
    /// `work_area` (shrinking if the saved size exceeds the monitor).
    pub fn clamp_to_work_area(&self, work_area: MonitorWorkArea) -> Self {
        let max_w = work_area.width.max(1);
        let max_h = work_area.height.max(1);
        let width = self.width.clamp(1, max_w);
        let height = self.height.clamp(1, max_h);
        let max_x = work_area.x.saturating_add((max_w - width) as i32);
        let max_y = work_area.y.saturating_add((max_h - height) as i32);
        Self {
            x: self.x.clamp(work_area.x, max_x),
            y: self.y.clamp(work_area.y, max_y),
            width,
            height,
            maximized: self.maximized,
            monitor_id: self.monitor_id.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_offscreen_and_oversized_window_placement() {
        let saved = WindowPlacement {
            x: 3200,
            y: -200,
            width: 2400,
            height: 900,
            maximized: true,
            monitor_id: Some("secondary".to_owned()),
        };
        let laptop = MonitorWorkArea {
            x: 0,
            y: 24,
            width: 1440,
            height: 876,
        };
        let restored = saved.clamp_to_work_area(laptop);
        assert_eq!(restored.x, 0);
        assert_eq!(restored.y, 24);
        assert_eq!(restored.width, 1440);
        assert_eq!(restored.height, 876);
        assert!(restored.maximized);
        assert_eq!(restored.monitor_id.as_deref(), Some("secondary"));
    }
}
