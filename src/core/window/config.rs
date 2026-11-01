use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn sync_window_title(&mut self) {
        let Some(window) = &self.runtime.window else {
            return;
        };
        let mut title = self.app.window_config().title;
        if self.app.window_modified() {
            title.push_str(" *");
        }
        if self.runtime.applied_window_title.as_deref() != Some(title.as_str()) {
            window.set_title(&title);
            #[cfg(feature = "accessibility")]
            self.runtime.accessibility_window_title.clone_from(&title);
            self.runtime.applied_window_title = Some(title);
        }
    }

    pub(super) fn sync_window_runtime_config(&mut self) {
        let Some(config) = self.app.window_runtime_config() else {
            return;
        };
        if self.runtime.applied_window_runtime_config == Some(config) {
            return;
        }
        let Some(window) = &self.runtime.window else {
            return;
        };
        if let Some((width, height)) = config.size {
            let _ = window.request_inner_size(LogicalSize::new(width, height));
        }
        if let Some((width, height)) = config.min_size {
            window.set_min_inner_size(Some(LogicalSize::new(width, height)));
        }
        if let Some((width, height)) = config.max_size {
            let base_min = self.app.window_config();
            let (min_width, min_height) = config
                .min_size
                .unwrap_or((base_min.min_width, base_min.min_height));
            // Keep the OS constraints satisfiable even if an app accidentally
            // requests a maximum smaller than its minimum on one dimension.
            window.set_max_inner_size(Some(LogicalSize::new(
                width.max(min_width),
                height.max(min_height),
            )));
        }
        if let Some(always_on_top) = config.always_on_top {
            window.set_window_level(if always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        }
        if let Some(decorations) = config.decorations {
            window.set_decorations(decorations);
        }
        match config.placement {
            Some(WindowPlacement::BottomRight)
                if self
                    .runtime
                    .applied_window_runtime_config
                    .and_then(|previous| previous.placement)
                    != Some(WindowPlacement::BottomRight) =>
            {
                let previous_placement = self
                    .runtime
                    .applied_window_runtime_config
                    .and_then(|previous| previous.placement);
                if !is_floating_placement(previous_placement) {
                    self.runtime.floating_restore_position = window.outer_position().ok();
                }
                if let Some(monitor) = window.current_monitor() {
                    let scale = window.scale_factor();
                    let (width, height) = config.size.unwrap_or_else(|| {
                        let size = window.inner_size();
                        (
                            f64::from(size.width) / scale,
                            f64::from(size.height) / scale,
                        )
                    });
                    let width = (width.max(1.0) * scale).round() as i64;
                    let height = (height.max(1.0) * scale).round() as i64;
                    let margin = (16.0 * scale).round() as i64;
                    let origin = monitor.position();
                    let size = monitor.size();
                    let x = i64::from(origin.x) + i64::from(size.width) - width - margin;
                    let y = i64::from(origin.y) + i64::from(size.height) - height - margin;
                    let requested = PhysicalPosition::new(
                        x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                        y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                    );
                    let monitors = window
                        .available_monitors()
                        .map(|monitor| (monitor.position(), monitor.size()));
                    window.set_outer_position(keep_window_reachable(
                        requested,
                        window.outer_size(),
                        monitors,
                    ));
                }
            }
            Some(WindowPlacement::AtPhysical { x, y })
                if self
                    .runtime
                    .applied_window_runtime_config
                    .and_then(|previous| previous.placement)
                    != Some(WindowPlacement::AtPhysical { x, y }) =>
            {
                if !is_floating_placement(
                    self.runtime
                        .applied_window_runtime_config
                        .and_then(|previous| previous.placement),
                ) {
                    self.runtime.floating_restore_position = window.outer_position().ok();
                }
                let monitors = window
                    .available_monitors()
                    .map(|monitor| (monitor.position(), monitor.size()));
                window.set_outer_position(keep_window_reachable(
                    PhysicalPosition::new(x, y),
                    window.outer_size(),
                    monitors,
                ));
            }
            Some(WindowPlacement::Restore)
                if is_floating_placement(
                    self.runtime
                        .applied_window_runtime_config
                        .and_then(|previous| previous.placement),
                ) =>
            {
                if let Some(position) = self.runtime.floating_restore_position.take() {
                    let monitors = window
                        .available_monitors()
                        .map(|monitor| (monitor.position(), monitor.size()));
                    window.set_outer_position(keep_window_reachable(
                        position,
                        window.outer_size(),
                        monitors,
                    ));
                }
            }
            _ => {}
        }
        self.runtime.applied_window_runtime_config = Some(config);
    }
}
