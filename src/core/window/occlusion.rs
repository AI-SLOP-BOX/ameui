use super::*;

pub(crate) fn should_pause_render_for_occlusion(
    window_occluded: bool,
    config: Option<&WindowConfig>,
) -> bool {
    window_occluded && config.is_none_or(|c| c.pause_when_occluded)
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn is_render_paused(&self) -> bool {
        self.tray_standby
            || self.window_suspended
            || should_pause_render_for_occlusion(self.window_occluded, self.window_config.as_ref())
    }

    pub(crate) fn reset_native_window_generation_state(&mut self) {
        self.window_suspended = true;
        self.canvas_redraw_due = None;
        self.canvas_only_redraw = false;
        self.resize_redraw_due = None;
        self.caret_blink_due = None;
        self.animation_redraw_due = None;
        self.drag_autoscroll_due = None;
        self.app_tick_due = None;
        self.debounce_due = None;
        self.pending_surface_size = None;
        self.window_mapped = false;
        self.window_occluded = false;
        self.surface_stall_count = 0;
        self.last_presented_frame = None;
        self.pending_input_releases = Default::default();
    }

    pub(crate) fn handle_window_occlusion(&mut self, occluded: bool) {
        self.window_occluded = occluded;
        if self.is_render_paused() {
            self.canvas_redraw_due = None;
            self.resize_redraw_due = None;
        } else if !occluded {
            self.canvas_only_redraw = false;
            if let Some(window) = &self.window {
                crate::platform::winit_adapter::WinitWindowAdapter::new(window).sync_refresh_rate();
                window.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_occlusion_event_translates_and_respects_opt_out() {
        assert_eq!(
            crate::event::translate(&winit::event::WindowEvent::Occluded(true), None),
            Some(AmeEvent::WindowOccluded { occluded: true })
        );
        assert_eq!(
            crate::event::translate(&winit::event::WindowEvent::Occluded(false), None),
            Some(AmeEvent::WindowOccluded { occluded: false })
        );

        let default_cfg = WindowConfig::default();
        assert!(should_pause_render_for_occlusion(true, Some(&default_cfg)));
        assert!(!should_pause_render_for_occlusion(
            false,
            Some(&default_cfg)
        ));

        let opt_out_cfg = WindowConfig::default().pause_when_occluded(false);
        assert!(!should_pause_render_for_occlusion(true, Some(&opt_out_cfg)));
    }

    struct StandbyTestApp;
    impl App for StandbyTestApp {}

    #[test]
    fn tray_standby_pauses_render_and_timers_even_when_not_occluded() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(StandbyTestApp, state_context, view_state);
        assert!(!app.is_render_paused());
        app.enter_tray_standby();
        assert!(app.is_render_paused());
        app.wake_from_tray_standby();
        assert!(!app.is_render_paused());
    }

    #[test]
    fn suspend_pauses_render_and_resets_window_generation_state() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(StandbyTestApp, state_context, view_state);
        let now = Instant::now();
        app.canvas_redraw_due = Some(now);
        app.canvas_only_redraw = true;
        app.resize_redraw_due = Some(now);
        app.caret_blink_due = Some(now);
        app.animation_redraw_due = Some(now);
        app.drag_autoscroll_due = Some(now);
        app.app_tick_due = Some(now);
        app.debounce_due = Some(now);
        app.pending_surface_size = Some(winit::dpi::PhysicalSize::new(640, 480));
        app.window_mapped = true;
        app.window_occluded = true;
        app.surface_stall_count = 3;
        app.last_presented_frame = Some(now);
        app.pending_input_releases.count = Some(1);
        app.pending_input_releases.started = Some(now);

        app.reset_native_window_generation_state();

        assert!(app.window_suspended);
        assert!(app.is_render_paused());
        assert!(app.canvas_redraw_due.is_none());
        assert!(!app.canvas_only_redraw);
        assert!(app.resize_redraw_due.is_none());
        assert!(app.caret_blink_due.is_none());
        assert!(app.animation_redraw_due.is_none());
        assert!(app.drag_autoscroll_due.is_none());
        assert!(app.app_tick_due.is_none());
        assert!(app.debounce_due.is_none());
        assert!(app.pending_surface_size.is_none());
        assert!(!app.window_mapped);
        assert!(!app.window_occluded);
        assert_eq!(app.surface_stall_count, 0);
        assert!(app.last_presented_frame.is_none());
        assert_eq!(app.pending_input_releases.count, None);
        assert!(app.pending_input_releases.started.is_none());

        app.window_suspended = false;
        assert!(!app.is_render_paused());
    }
}
