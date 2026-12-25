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
            || should_pause_render_for_occlusion(self.window_occluded, self.window_config.as_ref())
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
}
