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

const STORAGE_VERSION: &str = "v1";

fn escape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str(r"\\"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(value: &str) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next()? {
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                _ => return None,
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

impl WindowPlacement {
    /// Clamp this placement's size and origin so the entire window stays within
    /// `work_area` (shrinking if the saved size exceeds the monitor).
    ///
    /// Uses saturating `u32 -> i32` conversion so extreme work-area dimensions
    /// never wrap negative and panic inside `Ord::clamp`.
    pub fn clamp_to_work_area(&self, work_area: MonitorWorkArea) -> Self {
        let max_w = work_area.width.max(1);
        let max_h = work_area.height.max(1);
        let width = self.width.clamp(1, max_w);
        let height = self.height.clamp(1, max_h);
        let max_x = work_area
            .x
            .saturating_add(i32::try_from(max_w - width).unwrap_or(i32::MAX));
        let max_y = work_area
            .y
            .saturating_add(i32::try_from(max_h - height).unwrap_or(i32::MAX));
        Self {
            x: self.x.clamp(work_area.x, max_x),
            y: self.y.clamp(work_area.y, max_y),
            width,
            height,
            maximized: self.maximized,
            monitor_id: self.monitor_id.clone(),
        }
    }

    /// Selects the work area matching `self.monitor_id`, or falls back to the
    /// first available monitor (typically primary) when the saved monitor is
    /// no longer connected.
    #[must_use]
    pub fn select_work_area(
        &self,
        monitors: &[(Option<&str>, MonitorWorkArea)],
    ) -> Option<MonitorWorkArea> {
        if let Some(target_id) = self.monitor_id.as_deref()
            && let Some((_, area)) = monitors.iter().find(|(id, _)| *id == Some(target_id))
        {
            return Some(*area);
        }
        monitors.first().map(|(_, area)| *area)
    }

    /// Restores this placement within the matching monitor work area (or the
    /// first available monitor when the saved monitor is disconnected).
    #[must_use]
    pub fn restore_within(&self, monitors: &[(Option<&str>, MonitorWorkArea)]) -> Option<Self> {
        let area = self.select_work_area(monitors)?;
        Some(self.clamp_to_work_area(area))
    }

    /// Serializes this placement into a deterministic, dependency-free UTF-8
    /// text record suitable for config files or key-value stores.
    #[must_use]
    pub fn encode(&self) -> String {
        let maximized = u8::from(self.maximized);
        let monitor_line = self
            .monitor_id
            .as_deref()
            .map(|id| format!("1:{}", escape_field(id)))
            .unwrap_or_else(|| "0".to_owned());
        format!(
            "{STORAGE_VERSION}\n{}\n{}\n{}\n{}\n{maximized}\n{monitor_line}\n",
            self.x, self.y, self.width, self.height
        )
    }

    /// Parses a placement previously produced by [`Self::encode`]. Returns
    /// `None` on malformed input, unsupported versions, or non-positive sizes.
    #[must_use]
    pub fn decode(raw: &str) -> Option<Self> {
        let mut lines = raw.lines();
        if lines.next()? != STORAGE_VERSION {
            return None;
        }
        let x = lines.next()?.parse::<i32>().ok()?;
        let y = lines.next()?.parse::<i32>().ok()?;
        let width = lines.next()?.parse::<u32>().ok()?;
        let height = lines.next()?.parse::<u32>().ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let maximized = match lines.next()? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let monitor_line = lines.next()?;
        let monitor_id = if monitor_line == "0" {
            None
        } else {
            let escaped = monitor_line.strip_prefix("1:")?;
            Some(unescape_field(escaped)?)
        };
        if lines.next().is_some() {
            return None;
        }
        Some(Self {
            x,
            y,
            width,
            height,
            maximized,
            monitor_id,
        })
    }
}

fn nearest_work_area_index(x: i32, y: i32, monitors: &[(MonitorWorkArea, f64)]) -> Option<usize> {
    let px = i64::from(x);
    let py = i64::from(y);
    let mut best: Option<(i64, usize)> = None;
    for (index, (area, _)) in monitors.iter().enumerate() {
        let left = i64::from(area.x);
        let top = i64::from(area.y);
        let right = left + i64::from(area.width);
        let bottom = top + i64::from(area.height);
        let dx = if px < left {
            left - px
        } else if px >= right {
            px - right + 1
        } else {
            0
        };
        let dy = if py < top {
            top - py
        } else if py >= bottom {
            py - bottom + 1
        } else {
            0
        };
        let distance = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, index));
        }
    }
    best.map(|(_, index)| index)
}

fn clamp_position_in_area(
    x: i32,
    y: i32,
    window_w: u32,
    window_h: u32,
    area: MonitorWorkArea,
) -> (i32, i32) {
    let clamped = WindowPlacement {
        x,
        y,
        width: window_w,
        height: window_h,
        maximized: false,
        monitor_id: None,
    }
    .clamp_to_work_area(area);
    (clamped.x, clamped.y)
}

/// Clamps an explicit physical window origin `(x, y)` so a `window_w x
/// window_h` window's outer bounds stay within the nearest connected monitor
/// work area. Coordinates already inside a connected monitor are preserved
/// when the window fits; coordinates off every monitor snap into the nearest
/// one. Returns the original coordinates when no monitor is known.
#[must_use]
pub fn clamp_physical_position(
    x: i32,
    y: i32,
    window_w: u32,
    window_h: u32,
    monitors: &[MonitorWorkArea],
) -> (i32, i32) {
    let scaled: Vec<(MonitorWorkArea, f64)> = monitors.iter().map(|area| (*area, 1.0)).collect();
    let Some(index) = nearest_work_area_index(x, y, &scaled) else {
        return (x, y);
    };
    clamp_position_in_area(x, y, window_w, window_h, monitors[index])
}

/// Logical-unit variant of [`clamp_physical_position`] for windows that do not
/// exist yet: the logical size is converted to physical pixels with the
/// selected monitor's scale factor.
#[must_use]
pub fn clamp_logical_position(
    x: i32,
    y: i32,
    logical_width: f64,
    logical_height: f64,
    monitors: &[(MonitorWorkArea, f64)],
) -> (i32, i32) {
    let Some(index) = nearest_work_area_index(x, y, monitors) else {
        return (x, y);
    };
    let (area, scale) = monitors[index];
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let window_w = (logical_width.max(1.0) * scale)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32;
    let window_h = (logical_height.max(1.0) * scale)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32;
    clamp_position_in_area(x, y, window_w, window_h, area)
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

    #[test]
    fn clamp_to_work_area_handles_extreme_dimensions_without_panicking() {
        let saved = WindowPlacement {
            x: i32::MAX,
            y: i32::MIN,
            width: 100,
            height: 100,
            maximized: false,
            monitor_id: None,
        };
        let huge = MonitorWorkArea {
            x: 0,
            y: 0,
            width: u32::MAX,
            height: u32::MAX,
        };
        let restored = saved.clamp_to_work_area(huge);
        assert_eq!(restored.x, i32::MAX);
        assert_eq!(restored.y, 0);
        assert_eq!(restored.width, 100);
        assert_eq!(restored.height, 100);
    }

    #[test]
    fn encode_decode_round_trips_and_rejects_malformed_inputs() {
        let cases = [
            WindowPlacement {
                x: -1920,
                y: 48,
                width: 1280,
                height: 720,
                maximized: false,
                monitor_id: None,
            },
            WindowPlacement {
                x: 120,
                y: 80,
                width: 1440,
                height: 900,
                maximized: true,
                monitor_id: Some("DP-1 \\ main\nline\r".to_owned()),
            },
        ];
        for placement in cases {
            let encoded = placement.encode();
            assert_eq!(WindowPlacement::decode(&encoded), Some(placement));
        }

        assert_eq!(WindowPlacement::decode(""), None);
        assert_eq!(WindowPlacement::decode("v2\n0\n0\n800\n600\n0\n0\n"), None);
        assert_eq!(WindowPlacement::decode("v1\n0\n0\n0\n600\n0\n0\n"), None);
        assert_eq!(WindowPlacement::decode("v1\n0\n0\n800\n600\n2\n0\n"), None);
        assert_eq!(
            WindowPlacement::decode("v1\n0\n0\n800\n600\n0\n1:bad\\q\n"),
            None
        );
        assert_eq!(
            WindowPlacement::decode("v1\n0\n0\n800\n600\n0\n0\nextra\n"),
            None
        );
    }

    #[test]
    fn restores_on_matching_or_fallback_monitor() {
        let primary = MonitorWorkArea {
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
        };
        let secondary = MonitorWorkArea {
            x: 1440,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let saved = WindowPlacement {
            x: 1600,
            y: 100,
            width: 800,
            height: 600,
            maximized: false,
            monitor_id: Some("secondary".to_owned()),
        };

        let both = [(Some("primary"), primary), (Some("secondary"), secondary)];
        let on_secondary = saved.restore_within(&both).unwrap();
        assert_eq!(on_secondary.x, 1600);
        assert_eq!(on_secondary.y, 100);

        let unplugged = [(Some("primary"), primary)];
        let on_primary = saved.restore_within(&unplugged).unwrap();
        assert_eq!(on_primary.x, 640);
        assert_eq!(on_primary.y, 100);

        assert_eq!(saved.restore_within(&[]), None);
    }

    #[test]
    fn explicit_position_clamps_into_connected_monitor() {
        let laptop = MonitorWorkArea {
            x: 0,
            y: 24,
            width: 1440,
            height: 876,
        };
        assert_eq!(
            clamp_physical_position(3200, 200, 800, 600, &[laptop]),
            (640, 200)
        );
        assert_eq!(
            clamp_physical_position(-50, -50, 800, 600, &[laptop]),
            (0, 24)
        );
        assert_eq!(
            clamp_physical_position(100, 100, 800, 600, &[laptop]),
            (100, 100)
        );
        assert_eq!(
            clamp_physical_position(3200, 200, 800, 600, &[]),
            (3200, 200)
        );
    }

    #[test]
    fn explicit_position_preserves_connected_secondary_monitor() {
        let primary = MonitorWorkArea {
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
        };
        let secondary = MonitorWorkArea {
            x: 1440,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let left = MonitorWorkArea {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            clamp_physical_position(1600, 100, 800, 600, &[primary, secondary]),
            (1600, 100)
        );
        assert_eq!(
            clamp_physical_position(-1800, 50, 800, 600, &[primary, left]),
            (-1800, 50)
        );
        assert_eq!(
            clamp_physical_position(3000, 100, 800, 600, &[primary, secondary]),
            (2560, 100)
        );
    }

    #[test]
    fn explicit_position_with_scale_converts_logical_size() {
        let primary = MonitorWorkArea {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            clamp_logical_position(1500, 100, 800.0, 400.0, &[(primary, 2.0)]),
            (320, 100)
        );
    }

    #[test]
    fn restore_clamps_after_monitor_disconnect_or_dpi_change() {
        // Saved on a 2x external 1440x900 work area (logical 1440x900).
        let saved = WindowPlacement {
            x: 1400,
            y: 820,
            width: 1200,
            height: 800,
            maximized: false,
            monitor_id: Some("external".to_owned()),
        };
        let laptop = MonitorWorkArea {
            x: 0,
            y: 25,
            width: 1280,
            height: 720,
        };

        // Monitor disconnected: fall back to the laptop work area and clamp
        // the origin and size into it.
        let after_disconnect = saved
            .restore_within(&[(Some("laptop"), laptop)])
            .expect("fallback monitor restores");
        assert_eq!(after_disconnect.width, 1200);
        assert_eq!(after_disconnect.height, 720);
        assert_eq!(after_disconnect.x, 80);
        assert_eq!(after_disconnect.y, 25);

        // The saved monitor is still connected but its scale increased so its
        // logical work area shrank: clamp into the new smaller area too.
        let smaller_external = MonitorWorkArea {
            x: 1280,
            y: 0,
            width: 1024,
            height: 640,
        };
        let after_dpi_change = saved
            .restore_within(&[(Some("external"), smaller_external)])
            .expect("matching monitor restores");
        assert_eq!(after_dpi_change.width, 1024);
        assert_eq!(after_dpi_change.height, 640);
        assert_eq!(after_dpi_change.x, 1280);
        assert_eq!(after_dpi_change.y, 0);

        // Both monitors are gone: nothing to restore into.
        assert_eq!(saved.restore_within(&[]), None);
    }
}
