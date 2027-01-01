//! Interruptible enter/exit transition curves for overlays.
//!
//! Covers Modal/Dialog (`opacity` + `0.96 -> 1.0` scale), Drawer (opacity +
//! edge slide), Toast (opacity + slide), and CommandPalette (fast opacity +
//! `-6px -> 0` vertical nudge), honoring `reduced_motion`.

/// Overlay surface kind selecting the default enter/exit curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    Modal,
    DrawerLeft,
    DrawerRight,
    Toast,
    CommandPalette,
}

/// Visual transform snapshot emitted for a single animation frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayFrame {
    pub opacity: f32,
    pub scale: f32,
    pub translate_x_px: f32,
    pub translate_y_px: f32,
    /// `true` once the overlay is open enough to accept focus/keyboard input.
    pub interactive: bool,
    /// `true` when the overlay is fully exited and can be unmounted.
    pub unmounted: bool,
}

/// Default enter/exit durations (in milliseconds) for each overlay kind.
#[must_use]
pub fn default_durations_ms(kind: OverlayKind) -> (u64, u64) {
    match kind {
        OverlayKind::Modal => (180, 140),
        OverlayKind::DrawerLeft | OverlayKind::DrawerRight => (220, 180),
        OverlayKind::Toast => (200, 160),
        OverlayKind::CommandPalette => (120, 90),
    }
}

/// Interruptible enter/exit state machine for overlays.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayTransition {
    kind: OverlayKind,
    target_open: bool,
    reduced_motion: bool,
    progress: f32,
    enter_ms: u64,
    exit_ms: u64,
}

impl OverlayTransition {
    #[must_use]
    pub fn new(kind: OverlayKind, reduced_motion: bool) -> Self {
        let (enter_ms, exit_ms) = default_durations_ms(kind);
        Self {
            kind,
            target_open: false,
            reduced_motion,
            progress: 0.0,
            enter_ms,
            exit_ms,
        }
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if reduced {
            self.progress = if self.target_open { 1.0 } else { 0.0 };
        }
    }

    /// Sets the desired open/closed target without resetting current progress.
    pub fn set_open(&mut self, open: bool) {
        self.target_open = open;
        if self.reduced_motion {
            self.progress = if open { 1.0 } else { 0.0 };
        }
    }

    /// Advances the transition by `dt_ms` and returns the sampled frame.
    pub fn advance(&mut self, dt_ms: u64) -> OverlayFrame {
        if self.reduced_motion {
            self.progress = if self.target_open { 1.0 } else { 0.0 };
        } else if self.target_open {
            let step = if self.enter_ms == 0 {
                1.0
            } else {
                dt_ms as f32 / self.enter_ms as f32
            };
            self.progress = (self.progress + step).clamp(0.0, 1.0);
            if self.progress >= 1.0 - 1e-3 {
                self.progress = 1.0;
            }
        } else {
            let step = if self.exit_ms == 0 {
                1.0
            } else {
                dt_ms as f32 / self.exit_ms as f32
            };
            self.progress = (self.progress - step).clamp(0.0, 1.0);
            if self.progress <= 1e-3 {
                self.progress = 0.0;
            }
        }
        self.sample()
    }

    /// Samples the current frame using an ease-out cubic curve.
    #[must_use]
    pub fn sample(&self) -> OverlayFrame {
        let t = self.progress.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let inv = 1.0 - eased;

        let (scale, translate_x_px, translate_y_px) = match self.kind {
            OverlayKind::Modal => (0.96 + 0.04 * eased, 0.0, 0.0),
            OverlayKind::DrawerLeft => (1.0, -280.0 * inv, 0.0),
            OverlayKind::DrawerRight => (1.0, 280.0 * inv, 0.0),
            OverlayKind::Toast => (1.0, 0.0, 20.0 * inv),
            OverlayKind::CommandPalette => (1.0, 0.0, -6.0 * inv),
        };

        OverlayFrame {
            opacity: eased,
            scale,
            translate_x_px,
            translate_y_px,
            // Avoid blocking focus/keyboard input during final frames of entry.
            interactive: self.target_open && (self.reduced_motion || t >= 0.7),
            unmounted: !self.target_open && t <= 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_scales_from_096_to_1_and_is_interruptible() {
        let mut tr = OverlayTransition::new(OverlayKind::Modal, false);
        let f0 = tr.sample();
        assert!(f0.unmounted);
        assert!((f0.scale - 0.96).abs() < 1e-4);

        tr.set_open(true);
        let mid = tr.advance(90);
        assert!(mid.opacity > 0.0 && mid.opacity < 1.0);
        assert!(mid.scale > 0.96 && mid.scale < 1.0);

        // Interrupt mid-entry without jumping to 0 or 1.
        tr.set_open(false);
        let back = tr.advance(35);
        assert!(back.opacity < mid.opacity && back.opacity > 0.0);

        let done = tr.advance(500);
        assert!(done.unmounted);
        assert_eq!(done.opacity, 0.0);
    }

    #[test]
    fn command_palette_and_reduced_motion() {
        let mut pal = OverlayTransition::new(OverlayKind::CommandPalette, false);
        assert!((pal.sample().translate_y_px - (-6.0)).abs() < 1e-4);
        pal.set_open(true);
        let almost = pal.advance(90);
        assert!(almost.interactive);
        let full = pal.advance(100);
        assert_eq!(full.translate_y_px, 0.0);

        let mut reduced = OverlayTransition::new(OverlayKind::DrawerLeft, true);
        reduced.set_open(true);
        let f = reduced.sample();
        assert_eq!(f.opacity, 1.0);
        assert_eq!(f.translate_x_px, 0.0);
        assert!(f.interactive);
    }
}

#[cfg(test)]
mod subdivided_exit_tests {
    use super::*;

    #[test]
    fn subdivided_exit_reaches_unmounted_at_deadline() {
        let mut t = OverlayTransition::new(OverlayKind::Modal, false);
        let (enter, exit) = default_durations_ms(OverlayKind::Modal);
        t.set_open(true);
        for _ in 0..enter {
            t.advance(1);
        }
        t.set_open(false);
        for _ in 0..exit {
            t.advance(1);
        }
        assert!(t.sample().unmounted);
        assert_eq!(t.sample().opacity, 0.0);
    }
}
