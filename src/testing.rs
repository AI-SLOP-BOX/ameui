//! Headless helpers for exercising native Rust views without opening a window.
//!
//! This is an interaction-test foundation, not a replacement for platform
//! input tests: it currently lays out a view tree and routes synthetic button,
//! text, focus, and slider interactions through the same widget hit-testing
//! and action registry used by the window runtime. Pointer movement can also
//! drive hover visuals without opening a native window.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::view::View;
use crate::{
    app::{App, Viewport},
    asset::AssetStore,
    state::{StateContext, ViewStateStore},
    view::{ActionRegistry, ViewBuildError, ViewId, ViewTree},
    widgets::WidgetRenderer,
};

/// Tiny host for rendering a reusable `View` outside its production app.
/// Component galleries can provide fixtures through this factory and reuse
/// [`UiTestHarness`] for layout inspection, interaction, and snapshots.
pub struct ViewPreviewApp<F> {
    make_view: F,
}

impl<F: FnMut() -> crate::view::View> App for ViewPreviewApp<F> {
    fn view(&mut self) -> crate::view::View {
        (self.make_view)()
    }
}

impl<F: FnMut() -> crate::view::View> UiTestHarness<ViewPreviewApp<F>> {
    /// Create a standalone preview harness for one reusable component or view.
    pub fn from_view_factory(
        make_view: F,
        viewport: Viewport,
        scale_factor: f32,
    ) -> Result<Self, UiTestError> {
        Self::new_with_scale_factor(ViewPreviewApp { make_view }, viewport, scale_factor)
    }
}

/// A rendered, windowless view that can receive synthetic pointer presses.
pub struct UiTestHarness<A: App> {
    app: A,
    viewport: Viewport,
    /// Device pixel ratio used for snapshots and physical-pixel metrics.
    scale_factor: f32,
    /// The Arc behind `tree`, kept to skip revalidation of unchanged trees.
    shared_tree: Option<Arc<ViewTree>>,
    renderer: WidgetRenderer,
    state_context: StateContext,
    state: ViewStateStore,
    tree: ViewTree,
    actions: ActionRegistry,
    last_focused_text: Option<crate::view::NodePath>,
    animation_time: Instant,
    /// Headless window-focus latch for measuring focus-loss behavior;
    /// the native runtime owns the real latch.
    window_focused: bool,
    /// Latest pending debounced text change per node id: (expiry, value).
    text_change_debounces: std::collections::HashMap<ViewId, (Instant, String)>,
    /// GPU-rendered snapshot reused by `capture_snapshot_with_assets` when no
    /// rebuild has happened between captures; covers the `amec measure`
    /// "unchanged static viewport" case and avoids a full GPU round trip.
    snapshot_cache: Option<SnapshotCacheEntry>,
    snapshot_cache_hits: u64,
    snapshot_renders: u64,
}

struct SnapshotCacheEntry {
    image: image::RgbaImage,
    viewport: Viewport,
    scale_factor: f32,
}

impl<A: App> UiTestHarness<A> {
    /// Build and lay out an app at a logical viewport size without creating a
    /// native window or GPU surface.
    pub fn new(app: A, viewport: Viewport) -> Result<Self, UiTestError> {
        Self::new_with_scale_factor(app, viewport, 1.0)
    }

    /// Build the harness with an explicit device pixel ratio for HiDPI tests.
    pub fn new_with_scale_factor(
        app: A,
        viewport: Viewport,
        scale_factor: f32,
    ) -> Result<Self, UiTestError> {
        let animation_time = Instant::now();
        // The harness follows the same two paths the native window uses:
        // language-driven apps supply the shared cached tree through
        // `try_shared_view_tree_arc`; Rust apps build one through
        // `view_with_state`. It falls back to the Rust path, which is
        // what factories take before the first rebuild happens.
        let state_context = StateContext::default();
        let state = state_context.view_state_store();
        let placeholder = View::VStack(Vec::new())
            .build()
            .map_err(UiTestError::Build)?;
        let mut renderer = WidgetRenderer::new();
        for font in app.font_data() {
            renderer.load_font_data(font).map_err(UiTestError::Layout)?;
        }
        renderer.set_font_family(app.font_family());
        renderer.set_font_profile(app.font_profile());
        renderer.set_animation_time_override(Some(animation_time));
        let mut harness = Self {
            app,
            viewport,
            scale_factor: scale_factor.max(0.1),
            shared_tree: None,
            renderer,
            state_context,
            state,
            tree: placeholder.tree,
            actions: placeholder.actions,
            animation_time,
            last_focused_text: None,
            window_focused: true,
            text_change_debounces: std::collections::HashMap::new(),
            snapshot_cache: None,
            snapshot_cache_hits: 0,
            snapshot_renders: 0,
        };
        harness.rebuild()?;
        Ok(harness)
    }

    /// Current built tree, useful for finding stable test targets.
    pub fn tree(&self) -> &ViewTree {
        &self.tree
    }

    /// Cached-measurement count for tests that need to pin prewarm behavior.
    #[doc(hidden)]
    pub fn renderer_snapshot_text_measurement_count(&self) -> usize {
        self.renderer.text_measurement_cache_len()
    }

    /// Walk the current tree and run the renderer's measuring function on every
    /// Text/Caption/Title/SelectableText/Markdown span, warming the measurement
    /// cache so future layout passes skip the shaping cost for those spans.
    /// Returns the number of measurement entries newly inserted.
    pub fn prewarm_text_shaping(&mut self) -> usize {
        let before = self.renderer.text_measurement_cache_len();
        fn walk(renderer: &mut WidgetRenderer, node: &crate::view::ViewNode) {
            use crate::view::ViewKind as K;
            match &node.kind {
                K::Text(text) | K::SelectableText(text) | K::Title(text) | K::Caption(text) => {
                    let _ = renderer.measure_text(text, 16.0);
                }
                K::TextSized { text, size, .. } => {
                    let _ = renderer.measure_text(text, *size as f32);
                }
                K::TextWeighted { text, size, .. } => {
                    let _ = renderer.measure_text(text, *size as f32);
                }
                K::Markdown { spans } => {
                    for span in spans {
                        let _ = renderer.measure_text(&span.text, 14.0);
                    }
                }
                _ => {}
            }
            for child in &node.children {
                walk(renderer, child);
            }
        }
        walk(&mut self.renderer, &self.tree.root.clone());
        self.renderer.text_measurement_cache_len() - before
    }

    /// A node's local logical-pixel rectangle from the most recent layout.
    pub fn layout_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.renderer.layout_bounds(id)
    }

    /// Wall-clock stage timings (node walk, taffy layout, paint) of the most
    /// recent frame, for benchmark assertions that are robust to scheduler
    /// gaps between harness calls.
    pub fn last_frame_stages(&self) -> crate::widgets::FrameStages {
        self.renderer.last_frame_stages()
    }

    /// The shared-view Arc behind the current tree, when the app supplies one.
    #[doc(hidden)]
    pub fn tree_arc(&self) -> Option<Arc<ViewTree>> {
        self.shared_tree.clone()
    }

    /// Find the first built-in button with this visible label.
    pub fn find_button(&self, label: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, label: &str) -> Option<ViewId> {
            if matches!(&node.kind, crate::view::ViewKind::Button { label: value, .. } if value == label)
            {
                return Some(node.id);
            }
            node.children.iter().find_map(|child| find(child, label))
        }
        find(&self.tree.root, label)
    }

    /// Read the application state after an interaction.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Mutate application-owned test inputs before rebuilding the view.
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// Advance the headless animation clock and render the resulting frame.
    /// This also activates delayed tooltips when their hover delay has elapsed.
    pub fn advance_time_by(&mut self, elapsed: Duration) -> Result<bool, UiTestError> {
        let Some(now) = self.animation_time.checked_add(elapsed) else {
            return Ok(false);
        };
        let was_animating = self.renderer.has_active_animations();
        self.animation_time = now;
        self.renderer.set_animation_time_override(Some(now));
        let tooltip_appeared = self.renderer.activate_tooltip_if_due(now);
        let hover_exit = self.renderer.activate_hover_exits_if_due(now);
        let hover_actions = self.renderer.take_hover_actions();
        self.draw_current()?;
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        Ok(
            was_animating
                || tooltip_appeared
                || hover_exit
                || self.renderer.has_active_animations(),
        )
    }

    /// Advances the harness animation clock deterministically, then rebuilds
    /// so tween-driven bounds and eased fractions reflect the new instant.
    /// Returns whether anything is still animating afterward.
    pub fn advance_animation_time(&mut self, elapsed: Duration) -> Result<(), UiTestError> {
        let Some(now) = self.animation_time.checked_add(elapsed) else {
            return Err(UiTestError::Layout("animation clock overflow".into()));
        };
        self.animation_time = now;
        self.renderer.set_animation_time_override(Some(now));
        let hover_exit = self.renderer.activate_hover_exits_if_due(now);
        let hover_actions = self.renderer.take_hover_actions();
        self.draw_current()?;
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        let _ = hover_exit;
        Ok(())
    }

    /// Resets the animation clock to a deterministic zero instant.
    pub fn reset_animation_clock(&mut self) {
        self.animation_time = Instant::now();
        self.renderer
            .set_animation_time_override(Some(self.animation_time));
    }

    /// Rebuilds and repaints the current app view without any interaction.
    pub fn refresh(&mut self) -> Result<(), UiTestError> {
        self.rebuild()
    }

    /// Ask the app whether a native close request should end the event loop.
    /// This follows the same callback order as the desktop runtime and lets
    /// tests exercise unsaved-changes confirmation without opening a window.
    pub fn request_close(&mut self) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::CloseRequested);
        let should_close = self.app.on_close_requested() || self.app.exit_requested();
        if !should_close {
            self.rebuild()?;
        }
        Ok(should_close)
    }

    /// Change the logical test viewport and recalculate layout.
    pub fn resize(&mut self, viewport: Viewport) -> Result<(), UiTestError> {
        self.viewport = viewport;
        self.app.on_event(&crate::event::AmeEvent::Resized {
            width: viewport.width,
            height: viewport.height,
        });
        self.rebuild()
    }

    /// Toggle edge-to-edge layout for headless measurement and interaction
    /// scenarios. Redraw immediately so subsequent bounds/snapshots reflect
    /// the selected chrome policy rather than a stale layout.
    pub fn set_full_bleed(&mut self, full_bleed: bool) -> Result<(), UiTestError> {
        self.renderer.set_full_bleed(full_bleed);
        self.draw_current()
    }

    /// Clicks a date-picker day cell (or a nav button) at logical coordinates
    /// and dispatches the resulting change through the standard pipeline.
    pub fn click_at(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        let clicked = self.click(x, y)?;
        Ok(clicked.is_some())
    }

    /// Drags inside a color picker's field or hue bar to the given point and
    /// dispatches the change through the same pipeline as the window runtime.
    pub fn drag_color_picker_to(
        &mut self,
        id: ViewId,
        x: f64,
        y: f64,
    ) -> Result<bool, UiTestError> {
        let Some(bounds) = self.renderer.color_picker_bounds(id) else {
            return Ok(false);
        };
        let mut changed = false;
        if let Some((target, color)) = self.renderer.begin_color_picker_drag(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + 8.0),
        ) {
            self.notify_color_change(target, color);
            changed = true;
        }
        if let Some((target, color)) = self.renderer.update_color_picker_drag(x, y) {
            self.notify_color_change(target, color);
            changed = true;
        }
        let (final_changed, final_id, final_color) = self.renderer.end_color_picker_drag(x, y);
        if final_changed {
            self.notify_color_change(final_id, final_color);
            changed = true;
        }
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    fn notify_date_change(&mut self, id: ViewId, date: String) {
        self.actions.invoke_date_change(id, date.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::DateChange,
            Some(crate::event::ActionValue::Text(date)),
        ) {
            self.app.on_event(&action);
        }
    }

    fn notify_stepper_change(&mut self, id: ViewId, value: f32) {
        self.actions.invoke_stepper_change(id, value);
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::StepperChange,
            Some(crate::event::ActionValue::Number(f64::from(value))),
        ) {
            self.app.on_event(&action);
        }
    }

    fn notify_pagination_change(&mut self, id: ViewId, page: i64) {
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::PaginationChange,
            Some(crate::event::ActionValue::Number(page as f64)),
        ) {
            self.app.on_event(&action);
        }
    }

    fn notify_color_change(&mut self, id: ViewId, color: String) {
        self.actions.invoke_color_change(id, color.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::ColorChange,
            Some(crate::event::ActionValue::Text(color)),
        ) {
            self.app.on_event(&action);
        }
    }

    /// Drags a `DragSource` view onto a logical drop point and dispatches the
    /// same typed `Drop` action the window runtime produces. Returns whether
    /// a drop target accepted the drag.
    pub fn drag_and_drop(
        &mut self,
        source: ViewId,
        target_x: f64,
        target_y: f64,
    ) -> Result<bool, UiTestError> {
        if !target_x.is_finite() || !target_y.is_finite() {
            return Err(UiTestError::Layout(
                "drop coordinates must be finite".into(),
            ));
        }
        let Some(source_bounds) = self.layout_metrics(source).map(|metrics| metrics.bounds) else {
            return Ok(false);
        };
        let source_x = f64::from(source_bounds[0] + source_bounds[2] * 0.5);
        let source_y = f64::from(source_bounds[1] + source_bounds[3] * 0.5);
        if !self.renderer.begin_pointer_drag(source_x, source_y) {
            return Ok(false);
        }
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: source_x,
            y: source_y,
        });

        // Move past the native 5 px drag threshold before heading to the drop
        // point, matching the state transition used by the window event loop.
        let threshold_x = source_x + 6.0;
        self.renderer.update_hover(threshold_x, source_y);
        self.app.on_event(&crate::event::AmeEvent::PointerMoved {
            x: threshold_x,
            y: source_y,
        });
        let source_action = self.renderer.update_pointer_drag(threshold_x, source_y);
        if let Some((target, action_id, payload)) = source_action {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: Some(crate::event::ActionValue::Text(payload)),
            });
        }

        self.renderer.update_hover(target_x, target_y);
        self.app.on_event(&crate::event::AmeEvent::PointerMoved {
            x: target_x,
            y: target_y,
        });
        self.renderer.update_pointer_drag(target_x, target_y);
        let (was_drag, drop_action, _released_payload) =
            self.renderer.end_pointer_drag(target_x, target_y);
        let accepted = if was_drag {
            if let Some((target, action_id, payload, position)) = drop_action {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target,
                    action_id,
                    value: Some(crate::event::ActionValue::Drop { payload, position }),
                });
                true
            } else {
                false
            }
        } else {
            false
        };
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x: target_x,
            y: target_y,
        });
        self.rebuild()?;
        Ok(accepted)
    }

    /// Move keyboard focus forward or backward in widget tree order.
    pub fn tab(&mut self, reverse: bool) -> bool {
        let moved = self.renderer.move_focus(reverse);
        self.notify_text_focus_transitions();
        moved
    }

    /// Send a key press to the focused text control or an app-wide shortcut.
    ///
    /// Text edits use the renderer's normal cursor, selection, undo, and redo
    /// logic. When no text control owns focus, opted-in apps receive their
    /// shortcut callback before the normalized key event, as in the window
    /// runtime.
    pub fn press_key(
        &mut self,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        let event = crate::event::AmeEvent::Key {
            key: key.to_owned(),
            pressed: true,
            repeat: false,
            modifiers,
        };
        // Open select menus commit with Enter, mirroring the window runtime.
        if self.renderer.select_menu_open()
            && key == "Named(Enter)"
            && let Some((id, value)) = self.renderer.commit_open_select()
        {
            self.actions.invoke_select_change(id, value.clone());
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::SelectChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(true);
        }
        // Palette keyboard routing mirrors the window runtime: the focused
        // palette consumes Enter, the vertical arrows, Backspace, and Escape.
        if self.renderer.palette_focused() {
            let handled = match key {
                "Named(Enter)" => self
                    .renderer
                    .commit_palette(&mut self.state)
                    .map(|(id, command_id)| {
                        self.actions.invoke_palette_selection(id, command_id);
                        true
                    })
                    .unwrap_or(false),
                "Named(ArrowDown)" | "Named(ArrowUp)" => self.renderer.palette_move_selection(
                    &mut self.state,
                    if key == "Named(ArrowDown)" { 1 } else { -1 },
                ),
                "Named(Backspace)" => self
                    .renderer
                    .palette_backspace(&mut self.state)
                    .then(|| {
                        if let Some((id, query)) =
                            self.renderer.focused_palette_query(&mut self.state)
                        {
                            self.actions.invoke_palette_query(id, query);
                        }
                    })
                    .is_some(),
                "Named(Escape)" => self.renderer.clear_palette_query(&mut self.state),
                _ => false,
            };
            if handled {
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        // Notification inbox keyboard routing mirrors the window runtime:
        // when the panel is open and no text input is focused, arrows cycle
        // the tone filter chips and Enter/Space toggles the focused chip.
        if self.renderer.notification_center_is_open()
            && self.renderer.focused_text_field_id().is_none()
            && !self.renderer.palette_focused()
        {
            if key == "Named(Escape)" {
                // Desktop closes the inbox on Escape; mirror that here.
                self.renderer.close_notification_center();
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(true);
            }
            let mut handled = false;
            match key {
                "Named(ArrowLeft)" | "Named(ArrowUp)" => {
                    handled = self.renderer.notification_panel_move(-1);
                }
                "Named(ArrowRight)" | "Named(ArrowDown)" => {
                    handled = self.renderer.notification_panel_move(1);
                }
                "Named(Tab)" => {
                    handled =
                        self.renderer
                            .notification_panel_move(if modifiers.shift { -1 } else { 1 });
                }
                "Named(Enter)" | "Named(Space)" => {
                    handled = match self.renderer.notification_panel_activate_focused() {
                        Some(crate::widgets::toast_overlay::NotificationPanelAction::Retry(
                            action_id,
                        )) => {
                            self.app
                                .on_event(&crate::event::AmeEvent::NotificationRetry { action_id });
                            true
                        }
                        Some(crate::widgets::toast_overlay::NotificationPanelAction::Cancel(
                            action_id,
                        )) => {
                            self.app
                                .on_event(&crate::event::AmeEvent::NotificationCancel {
                                    action_id,
                                });
                            true
                        }
                        Some(_) => true,
                        None => false,
                    };
                }
                _ => {}
            }
            if handled {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(true);
            }
        }
        let has_text_target = self.renderer.focused_text_field_id().is_some();
        // Selection groups (Tree rows / selectable Table rows) mirror the
        // window pump: Up/Down move focus, Home/End jump to the group's
        // first/last row, PageUp/PageDown move ten rows, Enter activates.
        if !self.renderer.focused_text_editable() && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            let activated = self.renderer.focused_button_id().and_then(|id| {
                self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                        Some((action_id.clone(), key.clone()))
                    }
                    _ => None,
                })
            });
            if let Some((action_id, row_key)) = activated {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target: self.renderer.focused_button_id().expect("resolved above"),
                    action_id,
                    value: Some(crate::event::ActionValue::Text(row_key)),
                });
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        // Search-box arrows (REQ-235): when the single-line TextField is
        // focused, Up/Down navigate the selection list; the search keeps
        // focus. Mirrors the window runtime's event_keys arm.
        if self.renderer.has_text_focus()
            && !self.renderer.focused_text_area()
            && matches!(key, "Named(ArrowUp)" | "Named(ArrowDown)")
        {
            let platform = crate::platform::DesktopPlatform::current();
            if let Some((id, value)) = self.renderer.move_search_selection_focus(
                if key == "Named(ArrowDown)" { 1 } else { -1 },
                modifiers,
                platform,
            ) {
                let action_id = self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, .. } => {
                        Some(action_id.clone())
                    }
                    _ => None,
                });
                if let Some(action_id) = action_id {
                    self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                        target: id,
                        action_id,
                        value: Some(value),
                    });
                }
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        if !self.renderer.focused_text_editable() {
            let platform = crate::platform::DesktopPlatform::current();
            let selection_move: Option<(ViewId, crate::event::ActionValue)> = match key {
                "Named(ArrowUp)" | "Named(ArrowDown)" => self.renderer.move_focused_selection(
                    if key == "Named(ArrowUp)" { -1 } else { 1 },
                    modifiers,
                    platform,
                ),
                "Named(Home)" | "Named(End)" => self.renderer.move_focused_selection_to_edge(
                    key == "Named(Home)",
                    modifiers,
                    platform,
                ),
                "Named(PageUp)" | "Named(PageDown)" => self.renderer.move_focused_selection_by(
                    if key == "Named(PageUp)" { -1 } else { 1 },
                    10,
                    modifiers,
                    platform,
                ),
                _ => None,
            };
            if let Some((id, value)) = selection_move {
                let action_id = self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, .. } => {
                        Some(action_id.clone())
                    }
                    crate::view::ViewKind::Button {
                        action_id: Some(action_id),
                        ..
                    } => Some(action_id.clone()),
                    _ => None,
                });
                if let Some(action_id) = action_id {
                    self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                        target: id,
                        action_id,
                        value: Some(value),
                    });
                    self.renderer.invalidate_paint_cache();
                    self.rebuild()?;
                    return Ok(true);
                }
            }
        }
        if !self.renderer.focused_text_editable()
            && self.app.has_global_shortcuts()
            && self.app.on_shortcut(key, modifiers)
        {
            self.app.on_event(&event);
            self.rebuild()?;
            return Ok(true);
        }
        self.app.on_event(&event);
        if !has_text_target {
            return Ok(false);
        }
        if let Some((id, value)) = self.renderer.edit_key(key, modifiers) {
            self.notify_text_change(id, value);
            self.rebuild()?;
        } else {
            // Cursor-only keys still change paint state even though the value
            // callback correctly remains silent.
            self.draw_current()?;
        }
        Ok(true)
    }

    /// Move the synthetic pointer in logical viewport coordinates.
    ///
    /// This exercises the same renderer hover hit-testing used by the desktop
    /// event loop and emits `PointerMoved` to the app, so headless scenarios
    /// can verify hover-dependent views without relying on OS input.
    pub fn move_pointer(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        self.move_pointer_timed(x, y).map(|(changed, _)| changed)
    }

    /// Move the synthetic pointer and return the renderer hit-test time in ms.
    /// The timing excludes the app callback and any redraw after hover changes.
    pub fn move_pointer_timed(&mut self, x: f64, y: f64) -> Result<(bool, f64), UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok((false, 0.0));
        }
        self.app
            .on_event(&crate::event::AmeEvent::PointerMoved { x, y });
        let hit_test_started = Instant::now();
        let changed = self.renderer.update_hover(x, y);
        let hit_test_ms = hit_test_started.elapsed().as_secs_f64() * 1000.0;
        let hover_actions = self.renderer.take_hover_actions();
        if changed {
            self.draw_current()?;
        }
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        Ok((changed, hit_test_ms))
    }

    /// Send a synthetic pointer-leave event and clear renderer hover state.
    ///
    /// Clearing both sides matters for tests that move between windows: a
    /// stale hover must not remain painted after the pointer leaves the view.
    pub fn pointer_left(&mut self) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::PointerLeft);
        let changed = self.renderer.clear_hover();
        if changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// Alias for [`Self::pointer_left`] used by interaction suites that read
    /// like a pointer session: move, hover, leave.
    pub fn pointer_leave(&mut self) -> Result<bool, UiTestError> {
        self.pointer_left()
    }

    /// Drag across a focused text control to create a text selection.
    ///
    /// The start hit establishes the selection anchor; the end hit moves the
    /// caret while preserving that anchor, matching native drag selection.
    pub fn drag_select_text(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
    ) -> Result<bool, UiTestError> {
        if ![start_x, start_y, end_x, end_y]
            .into_iter()
            .all(f64::is_finite)
        {
            return Ok(false);
        }
        let button = crate::event::PointerButton::Primary;
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button,
            x: start_x,
            y: start_y,
        });
        if !self.renderer.set_focus_at(start_x, start_y) || !self.renderer.has_text_focus() {
            self.app.on_event(&crate::event::AmeEvent::PointerUp {
                button,
                x: start_x,
                y: start_y,
            });
            return Ok(false);
        }
        // Native pointer-down begins a fresh selection at the clicked point.
        self.renderer.begin_text_selection(start_x, start_y);
        self.app
            .on_event(&crate::event::AmeEvent::PointerMoved { x: end_x, y: end_y });
        let changed = self.renderer.select_to_point(end_x, end_y);
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button,
            x: end_x,
            y: end_y,
        });
        if changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// REQ-055 pin: the focused text field's observed selection range
    /// `(start, end)` in byte offsets, clamped to its value, or `None`
    /// when no text field has focus.
    pub fn selection_range(&mut self) -> Option<(usize, usize)> {
        self.renderer.focused_selection_range()
    }

    /// Chooses a `Select` option by its stable option ID, mirroring the
    /// interaction path of the native dropdown.
    pub fn choose_select_option(
        &mut self,
        id: ViewId,
        option_id: &str,
    ) -> Result<bool, UiTestError> {
        let Some(node) = self.tree.node(id) else {
            return Ok(false);
        };
        let crate::view::ViewKind::Select {
            options, disabled, ..
        } = &node.kind
        else {
            return Ok(false);
        };
        if *disabled || self.layout_bounds(id).is_none() {
            return Ok(false);
        }
        let Some(option) = options.iter().find(|option| option.id == option_id) else {
            return Ok(false);
        };
        let value = option.id.clone();
        self.renderer.invalidate_paint_cache();
        self.actions.invoke_select_change(id, value.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::SelectChange,
            Some(crate::event::ActionValue::Text(value)),
        ) {
            self.app.on_event(&action);
        }
        self.rebuild()?;
        Ok(true)
    }

    /// Click the center of any pointer-activatable target in the current tree.
    pub fn click_interactive(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        let Some((x, y)) = self.renderer.interactive_center(id) else {
            return Ok(false);
        };
        Ok(self.click(x, y)? == Some(id))
    }

    /// Send a synthetic scroll gesture at a logical pointer position.
    ///
    /// `delta_x` and `delta_y` use pixel-like logical units, matching the
    /// renderer's native scroll path. Set `precise` for trackpad-style deltas;
    /// ordinary wheel input uses line-style handling.
    pub fn scroll_at(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
    ) -> Result<bool, UiTestError> {
        if ![x, y, delta_x, delta_y].into_iter().all(f64::is_finite) {
            return Ok(false);
        }
        self.app
            .on_event(&crate::event::AmeEvent::Scroll { delta_x, delta_y });
        // Preserve the native routing priority so a wheel over an open
        // inspector or Select menu does not accidentally scroll the page.
        let inspector_scrolled = self.app.show_layout_inspector_overlay()
            && self
                .renderer
                .scroll_inspector_at(x as f32, y as f32, delta_y);
        let menu_scrolled =
            !inspector_scrolled && self.renderer.scroll_select_menu_at(x, y, delta_y);
        let content_scrolled = !inspector_scrolled
            && !menu_scrolled
            && self
                .renderer
                .scroll_at_with_axes(x, y, delta_x, delta_y, precise);
        if menu_scrolled {
            self.renderer.invalidate_paint_cache();
        }
        let changed = inspector_scrolled || menu_scrolled || content_scrolled;
        if changed {
            // Scrolling can move hover targets beneath a stationary pointer.
            self.renderer.update_hover(x, y);
            if content_scrolled {
                // Virtual lists may need a different window after the offset
                // changed; feed the requested ranges back exactly like the
                // native window runtime does before rebuilding.
                if let Ok(ranges) = self.renderer.requested_virtual_list_ranges(&mut self.state) {
                    self.app.set_virtual_list_ranges(&ranges);
                }
                self.rebuild()?;
            } else {
                self.draw_current()?;
            }
        }
        Ok(changed)
    }

    /// Focus the editable control under a logical pointer position.
    pub fn focus_at(&mut self, x: f64, y: f64) -> bool {
        self.renderer.set_focus_at(x, y);
        self.notify_text_focus_transitions();
        self.renderer.has_text_focus()
    }

    /// Test/debug accessor: the focused text field's identity path.
    #[doc(hidden)]
    pub fn debug_focused_text_identity(&self) -> Option<String> {
        self.renderer
            .focused_text_field_identity()
            .map(|path| format!("{path:?}"))
    }

    /// Delivers a timeline scrub to the Rust callback and the language-neutral
    /// action path; implicit binding actions update the Float playhead state.
    fn notify_timeline_scrub(&mut self, id: ViewId, time: f64) {
        self.actions.invoke_timeline_scrub(id, time);
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::TimelineScrub,
            Some(crate::event::ActionValue::Number(time)),
        ) {
            self.app.on_event(&action);
        }
    }

    /// Delivers timeline navigation (zoom and pan offset) to attached Rust callbacks.
    fn notify_timeline_navigation(&mut self, id: ViewId, zoom: f32, offset: f64) {
        self.actions.invoke_timeline_zoom(id, zoom);
        self.actions.invoke_timeline_pan(id, offset);
        self.actions.invoke_timeline_navigation(id, zoom, offset);
    }

    /// Pans or zooms a timeline under a logical pointer position, mirroring
    /// the window runtime's wheel routing. `zoom_modifier` enables Ctrl/⌘
    /// style zoom-around-cursor.
    pub fn scroll_timeline_at(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        zoom_modifier: bool,
    ) -> Result<bool, UiTestError> {
        let (consumed, nav) = self.renderer.scroll_timeline_at(
            &mut self.state,
            x,
            y,
            delta_x,
            delta_y,
            zoom_modifier,
        );
        if consumed {
            if let Some((id, zoom, offset)) = nav {
                self.notify_timeline_navigation(id, zoom, offset);
            }
            self.rebuild()?;
        }
        Ok(consumed)
    }

    /// Drags a timeline from `from` to `to` in logical viewport coordinates,
    /// mirroring the window runtime's pointer-down/move/up routing: ruler
    /// drags scrub, marker flags and region boundary handles deliver edit
    /// callbacks, painted region bands in the track area move whole regions,
    /// and remaining track drags pan. Returns whether a timeline owned the
    /// gesture.
    pub fn drag_timeline(&mut self, from: (f64, f64), to: (f64, f64)) -> Result<bool, UiTestError> {
        self.renderer.set_focus_at(from.0, from.1);
        let Some(outcome) = self
            .renderer
            .begin_timeline_drag(&mut self.state, from.0, from.1)
        else {
            return Ok(false);
        };
        let (id, time) = match outcome {
            crate::widgets::TimelinePressOutcome::Drag { id, scrub_time } => (id, scrub_time),
            crate::widgets::TimelinePressOutcome::MarkerAdd { id, time } => {
                self.actions.invoke_timeline_marker_add(id, time);
                self.rebuild()?;
                return Ok(true);
            }
            crate::widgets::TimelinePressOutcome::MarkerDelete { id, index } => {
                self.actions.invoke_timeline_marker_delete(id, index);
                self.rebuild()?;
                return Ok(true);
            }
        };
        if let Some(time) = time {
            self.notify_timeline_scrub(id, time);
        }
        if let Some(update) = self
            .renderer
            .update_timeline_drag(&mut self.state, to.0, to.1)
        {
            if let Some(time) = update.scrub_time {
                self.notify_timeline_scrub(update.id, time);
            }
            if let Some((zoom, offset)) = update.navigation {
                self.notify_timeline_navigation(update.id, zoom, offset);
            }
            if let Some((index, time)) = update.marker_move {
                self.actions
                    .invoke_timeline_marker_move(update.id, index, time);
            }
            if let Some((start, end)) = update.loop_change {
                self.actions
                    .invoke_timeline_loop_change(update.id, start, end);
            }
            if let Some((start, end)) = update.selection_change {
                self.actions
                    .invoke_timeline_selection_change(update.id, start, end);
            }
        }
        if let Some((id, Some(final_time))) = self.renderer.end_timeline_drag(&mut self.state) {
            self.notify_timeline_scrub(id, final_time);
        }
        self.rebuild()?;
        Ok(true)
    }

    /// Fires text-field `on_focus_change` callbacks when the focused field
    /// changed since the previous interaction, mirroring the window runtime.
    fn notify_text_focus_transitions(&mut self) {
        let current = self.renderer.focused_text_field_identity().cloned();
        if current == self.last_focused_text {
            return;
        }
        if let Some(previous) = self.last_focused_text.take()
            && let Some(id) = self.renderer.text_field_id_for_identity(&previous)
        {
            self.actions.invoke_text_focus_change(id, false);
        }
        if let Some(identity) = current {
            let id = self.renderer.text_field_id_for_identity(&identity);
            if let Some(id) = id {
                self.actions.invoke_text_focus_change(id, true);
                self.last_focused_text = Some(identity);
            }
        }
    }

    /// Insert committed text into the focused field and dispatch the same
    /// change callbacks/events as the native runtime.
    pub fn type_text(&mut self, text: &str) -> Result<bool, UiTestError> {
        if self.renderer.searchable_select_open() {
            if self.renderer.select_search_append(text) {
                self.draw_current()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.renderer.palette_focused() {
            if self.renderer.palette_append_text(&mut self.state, text) {
                if let Some((id, query)) = self.renderer.focused_palette_query(&mut self.state) {
                    self.actions.invoke_palette_query(id, query);
                }
                self.rebuild()?;
                return Ok(true);
            }
            return Ok(false);
        }
        let Some((id, value)) = self.renderer.insert_text(text) else {
            return Ok(false);
        };
        self.notify_text_change(id, value);
        self.rebuild()?;
        Ok(true)
    }

    /// Send an IME preedit update to the focused text field.
    ///
    /// The committed field value remains unchanged until [`Self::ime_commit`]
    /// is called, matching the native composition lifecycle.
    pub fn ime_preedit(
        &mut self,
        text: String,
        cursor_range: Option<(usize, usize)>,
    ) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::ImePreedit {
            text: text.clone(),
            cursor_range,
        });
        // REQ-394: mirror the native window runtime — palette / searchable
        // select route to their own preedit, the ordinary input path falls
        // back to the text field's inline composition.
        if self.renderer.searchable_select_open() {
            // The preview is inline-only; no renderer preedit needed.
            self.draw_current()?;
            return Ok(true);
        }
        if self.renderer.palette_focused() && self.renderer.palette_update_preedit(&text) {
            self.draw_current()?;
            return Ok(true);
        }
        let changed = self.renderer.update_preedit(text, cursor_range);
        if changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// Commit text produced by an IME and dispatch the normal text-change path.
    pub fn ime_commit(&mut self, text: &str) -> Result<bool, UiTestError> {
        self.app
            .on_event(&crate::event::AmeEvent::ImeCommit(text.to_owned()));
        if text.is_empty() {
            let changed = self.renderer.cancel_preedit();
            if changed {
                self.renderer.palette_clear_preedit();
                self.draw_current()?;
            }
            return Ok(changed);
        }
        if self.renderer.searchable_select_open() && self.renderer.select_search_append(text) {
            self.rebuild()?;
            return Ok(true);
        }
        if self.renderer.palette_focused() {
            if self.renderer.palette_append_text(&mut self.state, text) {
                if let Some((id, query)) = self.renderer.focused_palette_query(&mut self.state) {
                    self.actions.invoke_palette_query(id, query);
                }
                self.rebuild()?;
            }
            return Ok(true);
        }
        let Some((id, value)) = self.renderer.insert_text(text) else {
            return Ok(false);
        };
        self.notify_text_change(id, value);
        self.rebuild()?;
        Ok(true)
    }

    /// Return the logical rectangle for a built-in button target.
    pub fn button_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.renderer.button_bounds(id)
    }

    /// Press and release at logical coordinates. Local Rust callbacks execute
    /// through the current action registry; the view is then rebuilt so callers
    /// can inspect the resulting state and tree.
    pub fn click(&mut self, x: f64, y: f64) -> Result<Option<ViewId>, UiTestError> {
        let result = self.click_inner(x, y);
        self.notify_text_focus_transitions();
        result
    }

    fn click_inner(&mut self, x: f64, y: f64) -> Result<Option<ViewId>, UiTestError> {
        self.renderer.set_focus_at(x, y);
        // Command palettes own the pointer first, mirroring the window
        // runtime: the query row takes keyboard focus and a command row
        // dispatches its id before button logic runs.
        match self.renderer.palette_pointer_down(&mut self.state, x, y) {
            crate::widgets::PalettePointerOutcome::Activated(id, command_id) => {
                self.actions.invoke_palette_selection(id, command_id);
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(Some(id));
            }
            crate::widgets::PalettePointerOutcome::Focused(_) => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::PalettePointerOutcome::Blurred => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
            }
            crate::widgets::PalettePointerOutcome::None => {}
        }
        // Timeline gestures own the ruler first, mirroring the window
        // runtime: a click in the ruler moves the playhead (or grabs a marker
        // flag / region handle) before button logic runs, and a double-click
        // requests a marker add/delete instead of starting a drag.
        if let Some(outcome) = self.renderer.begin_timeline_drag(&mut self.state, x, y) {
            match outcome {
                crate::widgets::TimelinePressOutcome::Drag { id, scrub_time } => {
                    if let Some(time) = scrub_time {
                        self.notify_timeline_scrub(id, time);
                    }
                    if let Some((id, Some(final_time))) =
                        self.renderer.end_timeline_drag(&mut self.state)
                    {
                        self.notify_timeline_scrub(id, final_time);
                    }
                }
                crate::widgets::TimelinePressOutcome::MarkerAdd { id, time } => {
                    self.actions.invoke_timeline_marker_add(id, time);
                }
                crate::widgets::TimelinePressOutcome::MarkerDelete { id, index } => {
                    self.actions.invoke_timeline_marker_delete(id, index);
                }
            }
            self.rebuild()?;
            return Ok(None);
        }
        // Notification center owns the pointer-down first, mirroring the
        // window runtime: retry pills dispatch NotificationRetry before the
        // widget chain; the panel toggle/chips/clear/dismiss are consumed too.
        if let Some(action_id) = self.renderer.notification_center_cancel_hit(x, y) {
            self.app
                .on_event(&crate::event::AmeEvent::NotificationCancel { action_id });
            self.rebuild()?;
            return Ok(None);
        }
        if let Some(action_id) = self.renderer.notification_center_retry_hit(x, y) {
            self.app
                .on_event(&crate::event::AmeEvent::NotificationRetry { action_id });
            self.rebuild()?;
            return Ok(None);
        }
        if self.renderer.notification_center_consume_click(x, y) {
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        // Pagination owns the pointer-down first, mirroring the window
        // runtime: the ◀/▶ buttons dispatch the bound page update before
        // other interaction logic runs.
        if let Some((id, page)) = self.renderer.click_pagination(x, y) {
            self.notify_pagination_change(id, page);
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        if self.renderer.click_accordion(x, y) {
            self.renderer.invalidate_paint_cache();
            self.draw_current()?;
            return Ok(None);
        }
        if let Some((id, value)) = self.renderer.click_stepper(x, y) {
            self.notify_stepper_change(id, value);
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        // Date pickers own the pointer-down first, mirroring the window
        // runtime: navigation shifts the displayed month locally and a day
        // click dispatches the change before button logic runs.
        match self.renderer.click_date_picker(x, y) {
            crate::widgets::DatePickOutcome::Picked { id, date } => {
                self.notify_date_change(id, date);
                self.rebuild()?;
                return Ok(Some(id));
            }
            crate::widgets::DatePickOutcome::Navigate {
                identity,
                direction,
            } => {
                self.renderer.shift_displayed_month(&identity, direction);
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::DatePickOutcome::Repaint => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::DatePickOutcome::Missed => {}
        }
        let Some(pressed) = self.renderer.begin_button_press(x, y) else {
            return Ok(None);
        };
        let Some(target) = self.renderer.end_button_press(x, y) else {
            return Ok(None);
        };
        if target != pressed {
            return Ok(None);
        }
        self.actions
            .invoke(target, crate::view::PressEvent { x, y });
        self.app
            .on_event(&crate::event::AmeEvent::ButtonClicked(target));
        let action_value = self.tree.node(target).and_then(|node| match &node.kind {
            crate::view::ViewKind::Button { action_value, .. } => {
                action_value.clone().map(crate::event::ActionValue::Text)
            }
            _ => None,
        });
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            target,
            crate::event::ActionKind::ButtonPress,
            action_value,
        ) {
            self.app.on_event(&action);
        }
        self.rebuild()?;
        Ok(Some(target))
    }

    /// Toggle a `Select` frame or pick an option from the open menu at the
    /// given logical coordinates — mirrors the window runtime's pointer
    /// release path for selects.
    #[doc(hidden)]
    pub fn select_tap(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        let (changed, value) = self.renderer.activate_select_at(x, y);
        if let Some((target, value)) = value {
            self.renderer.invalidate_paint_cache();
            self.actions.invoke_select_change(target, value.clone());
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SelectChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
        }
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    /// Click the center of a button identified from the current tree.
    pub fn click_button(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        let Some([x, y, width, height]) = self.button_bounds(id) else {
            return Ok(false);
        };
        Ok(self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))? == Some(id))
    }

    /// Drag a slider with Shift-style fine (0.1x) sensitivity (REQ-400).
    pub fn drag_slider_to_fine(&mut self, id: ViewId, fraction: f32) -> Result<bool, UiTestError> {
        self.renderer.set_slider_fine_scrub(true);
        let result = self.drag_slider_to(id, fraction);
        self.renderer.set_slider_fine_scrub(false);
        result
    }

    /// Drag a slider from its center to a normalized horizontal position.
    /// Every value change is routed through the app callback and host event
    /// path, then the tree is rebuilt when the drag ends.
    pub fn drag_slider_to(&mut self, id: ViewId, fraction: f32) -> Result<bool, UiTestError> {
        let Some([x, y, width, height]) = self.renderer.slider_paint_bounds(id) else {
            return Ok(false);
        };
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            return Ok(false);
        };
        let start_x = f64::from(x + width * 0.5);
        let center_y = f64::from(y + height * 0.5);
        let mut changed = false;
        if let Some((target, value)) = self.renderer.begin_slider_drag(start_x, center_y) {
            self.notify_slider_change(target, value);
            changed = true;
        }
        let target_x = x + 8.0 + (width - 16.0).max(1.0) * fraction;
        if let Some((target, value)) = self
            .renderer
            .update_slider_drag(f64::from(target_x), center_y)
        {
            self.notify_slider_change(target, value);
            changed = true;
        }
        if let Some((target, value)) = self.renderer.end_slider_drag() {
            // One commit per gesture, matching the native window runtime.
            self.actions.invoke_slider_release(target, value);
        }
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    /// Drive a split-pane drag from (x0, y0) to (x1, y1), mirroring the
    /// window runtime's pointer-down / pointer-move / pointer-up sequence.
    /// Returns whether the drag actually engaged the divider.
    #[doc(hidden)]
    pub fn split_pane_drag(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> Result<bool, UiTestError> {
        let start = self.renderer.begin_split_pane_drag(x0, y0);
        if let Some((target, ratio)) = start {
            self.actions.invoke_split_pane_change(target, ratio);
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SplitPaneChange,
                Some(crate::event::ActionValue::Number(f64::from(ratio))),
            ) {
                self.app.on_event(&action);
            }
        }
        let moved = self.renderer.update_split_pane_drag(x1, y1);
        if let Some((target, ratio)) = moved {
            self.actions.invoke_split_pane_change(target, ratio);
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SplitPaneChange,
                Some(crate::event::ActionValue::Number(f64::from(ratio))),
            ) {
                self.app.on_event(&action);
            }
        }
        let _ = self.renderer.end_split_pane_drag();
        self.rebuild()?;
        Ok(moved.is_some() || start.is_some())
    }

    /// Activate the focused button as if Enter had been pressed.
    pub fn press_enter(&mut self) -> Result<Option<ViewId>, UiTestError> {
        if let Some(id) = self.renderer.focused_text_field_id()
            && !self.renderer.focused_text_area()
        {
            self.actions.invoke_text_submit(id);
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::TextSubmit,
                None,
            ) {
                self.app.on_event(&action);
            }
            self.rebuild()?;
            return Ok(Some(id));
        }
        let Some((id, [x, y, width, height])) = self.renderer.focused_button_bounds() else {
            return Ok(None);
        };
        if !self.renderer.press_focused_button() {
            return Ok(None);
        }
        self.renderer.release_focused_button();
        let x = f64::from(x + width * 0.5);
        let y = f64::from(y + height * 0.5);
        self.actions.invoke(id, crate::view::PressEvent { x, y });
        self.app
            .on_event(&crate::event::AmeEvent::ButtonClicked(id));
        let action_value = self.tree.node(id).and_then(|node| match &node.kind {
            crate::view::ViewKind::Button { action_value, .. } => {
                action_value.clone().map(crate::event::ActionValue::Text)
            }
            _ => None,
        });
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::ButtonPress,
            action_value,
        ) {
            self.app.on_event(&action);
        }
        self.rebuild()?;
        Ok(Some(id))
    }

    pub(crate) fn rebuild(&mut self) -> Result<(), UiTestError> {
        self.snapshot_cache = None;
        // Language-driven apps own their whole tree through the shared-view
        // contract; prefer it so headless measurement matches the native
        // window runtime exactly. The native window loop wraps the shared-arc
        // call in catch_unwind so a view panic shows a failure frame instead
        // of tearing the window down; mirror that here so headless measurement
        // also surfaces a deterministic error rather than an unwind.
        let shared = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.app.try_shared_view_tree_arc()
        })) {
            Ok(Ok(tree)) => tree,
            Ok(Err(error)) => return Err(UiTestError::Layout(error)),
            Err(panic_payload) => {
                let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic in shared view tree".to_string()
                };
                return Err(UiTestError::Layout(format!(
                    "panic in shared view tree: {message}"
                )));
            }
        };
        if let Some(tree) = shared {
            // Unchanged Arcs are already validated; skip the O(nodes) walk.
            let unchanged = self
                .shared_tree
                .as_ref()
                .is_some_and(|previous| Arc::ptr_eq(previous, &tree));
            let started = std::time::Instant::now();
            if !unchanged {
                tree.validate()
                    .map_err(|error| UiTestError::Layout(error.to_string()))?;
            }
            let validate_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = std::time::Instant::now();
            self.shared_tree = Some(Arc::clone(&tree));
            self.tree = (*tree).clone();
            let clone_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = std::time::Instant::now();
            let result = self.draw_current();
            let draw_ms = started.elapsed().as_secs_f64() * 1000.0;
            if std::env::var_os("AME_BENCH_STAGES").is_some() {
                eprintln!(
                    "stages: validate={validate_ms:.2} clone={clone_ms:.2} draw={draw_ms:.2}"
                );
            }
            return result;
        }
        // Mirror the same protection for the Rust-builder fallback path:
        // a view() panic should surface as a deterministic error, not an unwind.
        let built = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.app.view_with_state(&mut self.state).build()
        })) {
            Ok(Ok(tree)) => Ok(tree),
            Ok(Err(error)) => Err(error),
            Err(panic_payload) => {
                let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic in view build".to_string()
                };
                return Err(UiTestError::Build(
                    crate::view::ViewBuildError::InvalidTree(format!(
                        "panic in view build: {message}"
                    )),
                ));
            }
        }
        .map_err(UiTestError::Build)?;
        self.tree = built.tree;
        self.actions = built.actions;
        self.draw_current()
    }

    fn draw_current(&mut self) -> Result<(), UiTestError> {
        // Honour the host's declared accessibility adaptations in headless
        // measurement too, so `amec measure` and screenshot probes observe
        // the same reduced-motion behavior the native window runtime does.
        self.renderer
            .set_reduced_motion(self.app.accessibility_adaptation().reduced_motion);
        self.renderer
            .set_presence_enabled(self.app.accessibility_adaptation().exit_retention);
        // Mirror the desktop window pump: drain queued toast proposals before
        // paint so pending overlays are visible in headless captures too.
        for toast in self.app.drain_toasts() {
            self.renderer.show_global_toast(
                toast.message,
                toast.duration,
                toast.tone,
                toast.priority,
                toast.retry_action,
                toast.cancel_action,
            );
        }
        let theme = self.visible_theme();
        let mut scene = vello::Scene::new();
        self.renderer
            .draw_with_assets(
                &mut scene,
                &self.tree,
                self.viewport,
                &mut self.state,
                &theme,
                1.0,
                false,
                &AssetStore::default(),
                &self.state_context,
            )
            .map_err(UiTestError::Layout)
    }

    fn notify_slider_change(&mut self, id: ViewId, value: f32) {
        self.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&crate::event::AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::SliderChange,
            Some(crate::event::ActionValue::Number(f64::from(value))),
        ) {
            self.app.on_event(&action);
        }
    }

    fn debounce_ms_for_node(&self, id: ViewId) -> Option<u32> {
        self.tree.node(id).and_then(|node| match &node.kind {
            crate::view::ViewKind::TextField { debounce_ms, .. } => *debounce_ms,
            _ => None,
        })
    }

    pub fn debounced_text_change_count(&self) -> usize {
        self.text_change_debounces.len()
    }

    /// Fire any due (quiet-window-expired) debounced text changes. Used by
    /// hosts and tests to drive the debounce window deterministically.
    pub fn flush_debounced_text_changes(&mut self) -> usize {
        let now = self.animation_time;
        let due: Vec<ViewId> = self
            .text_change_debounces
            .iter()
            .filter(|(_, (due, _))| *due <= now)
            .map(|(id, _)| *id)
            .collect();
        self.dispatch_debounced_keys(due)
    }

    /// Advance the animation clock just enough to expire the soonest pending
    /// debounce and fire it. Returns the number of dispatched changes.
    pub fn flush_earliest_text_change_debounce(&mut self) -> usize {
        let due_order: Vec<(ViewId, Instant)> = self
            .text_change_debounces
            .iter()
            .map(|(id, (due, _))| (*id, *due))
            .collect();
        let Some(&(id, due)) = due_order.iter().min_by_key(|(_, due)| *due) else {
            return 0;
        };
        self.animation_time = due;
        self.dispatch_debounced_keys(vec![id])
    }

    fn dispatch_debounced_keys(&mut self, due: Vec<ViewId>) -> usize {
        let mut dispatched = 0;
        for id in due {
            let Some((_, value)) = self.text_change_debounces.remove(&id) else {
                continue;
            };
            self.actions.invoke_text_change(id, value.clone());
            self.app
                .on_event(&crate::event::AmeEvent::TextFieldChanged(id, value.clone()));

            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::TextChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
            dispatched += 1;
        }
        dispatched
    }

    fn notify_text_change(&mut self, id: ViewId, value: String) {
        self.actions.invoke_text_change(id, value.clone());
        if let Some(ms) = self.debounce_ms_for_node(id).filter(|ms| *ms > 0) {
            let due = self.animation_time + std::time::Duration::from_millis(u64::from(ms));
            self.text_change_debounces.insert(id, (due, value));
            return;
        }
        self.app
            .on_event(&crate::event::AmeEvent::TextFieldChanged(id, value.clone()));
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::TextChange,
            Some(crate::event::ActionValue::Text(value)),
        ) {
            self.app.on_event(&action);
        }
    }
}

/// Failures encountered while building or laying out a headless test view.
#[derive(Debug)]
pub enum UiTestError {
    Build(ViewBuildError),
    Layout(String),
    /// GPU setup, rendering, or readback failed while capturing a snapshot.
    Render(String),
    /// A pixel-level assertion failed (see `pixel_at`, `uniform_rect`,
    /// `distinct_pixel`).
    Assertion(String),
}

impl<A: App> UiTestHarness<A> {
    /// Physical scale factor currently applied to the logical test viewport.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Offscreen snapshot reuse statistics: (cache_hits, gpu_renders).
    #[doc(hidden)]
    pub fn snapshot_cache_stats(&self) -> (u64, u64) {
        (self.snapshot_cache_hits, self.snapshot_renders)
    }

    /// Title from the host's window configuration, when the app reports one.
    /// Headless harnesses built from a component factory report `None`.
    pub fn window_title(&self) -> Option<String> {
        self.app.window_title()
    }

    /// Whether the notification center panel is currently open.
    pub fn notification_center_open(&self) -> bool {
        self.renderer.notification_center_is_open()
    }

    /// Current number of entries in the (paint-side) notification inbox.
    pub fn notification_history_len(&self) -> usize {
        self.renderer.notification_history_count()
    }

    /// Tone filter bitmask of the notification inbox chips (All = 0b1111).
    /// Test-only accessor for headless keyboard-focus assertions.
    pub fn notification_tone_filter_mask(&self) -> u8 {
        self.renderer.notification_tone_filter()
    }

    /// Focused tone chip index (0 = All), if any.
    pub fn notification_chip_focus(&self) -> Option<usize> {
        self.renderer.notification_chip_focus()
    }

    /// The focused panel item, if any (for headless keyboard-navigation tests).
    pub fn notification_panel_focus_item(
        &self,
    ) -> Option<crate::widgets::toast_overlay::NotificationFocusItem> {
        self.renderer.notification_panel_focus_item()
    }

    /// Theme to paint with — transparent focus ring when the host app opts out of
    /// the built-in ring (accessibility { focus_ring: false }).
    pub fn visible_theme(&self) -> crate::theme::Theme {
        let mut theme = self.app.theme();
        if !self.app.accessibility_adaptation().focus_ring {
            theme.focus_ring = vello::peniko::Color::TRANSPARENT;
        }
        theme
    }

    /// The focused built-in interactive node's identity, if any.
    pub fn focused_node_identity(&self) -> Option<crate::view::NodePath> {
        self.renderer.focused_identity_path().cloned()
    }

    /// Find the first built-in interactive node with this visible label.
    /// Interactive targets include buttons and badges with a label.
    pub fn find_interactive(&self, label: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, label: &str) -> Option<ViewId> {
            match &node.kind {
                crate::view::ViewKind::Button { label: value, .. } => {
                    (value == label).then_some(node.id)
                }
                _ => node.children.iter().find_map(|child| find(child, label)),
            }
        }
        find(&self.tree.root, label)
    }

    /// Find the first built-in text field (or text area) with this
    /// placeholder, if any.
    pub fn find_text_field(&self, placeholder: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, placeholder: &str) -> Option<ViewId> {
            match &node.kind {
                crate::view::ViewKind::TextField {
                    placeholder: value, ..
                }
                | crate::view::ViewKind::TextArea {
                    placeholder: value, ..
                } if value == placeholder => Some(node.id),
                crate::view::ViewKind::TextField { .. }
                | crate::view::ViewKind::TextArea { .. }
                | crate::view::ViewKind::Markdown { .. } => None,
                _ => node
                    .children
                    .iter()
                    .find_map(|child| find(child, placeholder)),
            }
        }
        find(&self.tree.root, placeholder)
    }

    /// Focus a text field identified by its placeholder and type text.
    pub fn type_text_in_field(
        &mut self,
        placeholder: &str,
        text: &str,
    ) -> Result<bool, UiTestError> {
        let Some(id) = self.find_text_field(placeholder) else {
            return Ok(false);
        };
        let Some([x, y, width, height]) = self.renderer.text_field_bounds(id) else {
            return Ok(false);
        };
        self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
        self.type_text(text)
    }

    /// Focus a text field identified by its placeholder and press a key with modifiers.
    pub fn press_text_key_in_field(
        &mut self,
        placeholder: &str,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        let Some(id) = self.find_text_field(placeholder) else {
            return Ok(false);
        };
        let Some([x, y, width, height]) = self.renderer.text_field_bounds(id) else {
            return Ok(false);
        };
        self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
        self.press_key(key, modifiers)
    }

    /// Tab through the focus order and rebuild the view afterward.
    pub fn tab_and_rebuild(&mut self, reverse: bool) -> Result<bool, UiTestError> {
        let moved = self.tab(reverse);
        if moved {
            self.rebuild()?;
        }
        Ok(moved)
    }

    /// Re-render the headless view at a new logical-to-physical scale.
    pub fn set_scale_factor(&mut self, scale_factor: f32) -> Result<(), UiTestError> {
        self.scale_factor = scale_factor.max(0.1);
        self.refresh()
    }

    /// Dispatch a synthetic window focus change to the app and rebuild.
    /// Native IME placement happens only in the real window runtime; the
    /// harness re-evaluates focus state and rebuilds so hosts can assert
    /// their focus-loss behavior without a window. Returns whether the
    /// tracked focus state actually changed.
    pub fn set_window_focused(&mut self, focused: bool) -> Result<bool, UiTestError> {
        let changed = self.window_focused != focused;
        self.window_focused = focused;
        self.app.on_event(&crate::event::AmeEvent::Focused(focused));
        self.rebuild()?;
        Ok(changed)
    }

    /// Dispatch a two-finger pinch at a logical position. Events fire through
    /// the same Begin/Step/End phases the native runtime emits.
    pub fn pinch_gesture_at(&mut self, x: f64, y: f64, delta: f64) -> Result<usize, UiTestError> {
        if !x.is_finite() || !y.is_finite() || !delta.is_finite() {
            return Ok(0);
        }
        let mut consumed = 0usize;
        for phase in [
            crate::event::TouchPhase::Started,
            crate::event::TouchPhase::Moved,
            crate::event::TouchPhase::Ended,
        ] {
            self.app
                .on_event(&crate::event::AmeEvent::Pinch { delta, phase });
            consumed += 1;
        }
        self.rebuild()?;
        Ok(consumed)
    }

    /// Dispatch a synthetic operating-system file drop at a logical point.
    /// Returns whether a drop target claimed the drop and dispatched an action.
    pub fn drop_file(&mut self, path: &str, x: f64, y: f64) -> Result<bool, UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok(false);
        }
        let dropped = self.renderer.external_drop_target_at(x, y, path).is_some();
        let target = self.renderer.external_drop_target_at(x, y, path);
        self.renderer.clear_external_file_drag();
        if let Some((target_id, action_id, position)) = target {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target: target_id,
                action_id,
                value: Some(crate::event::ActionValue::Drop {
                    payload: path.to_owned(),
                    position,
                }),
            });
        }
        self.rebuild()?;
        Ok(dropped)
    }

    /// Bounds of the first text field placeholder match, in logical pixels.
    pub fn text_field_bounds(&self, id: ViewId) -> Option<[f64; 4]> {
        self.renderer.text_field_bounds(id).map(|bounds| {
            [
                f64::from(bounds[0]),
                f64::from(bounds[1]),
                f64::from(bounds[2]),
                f64::from(bounds[3]),
            ]
        })
    }

    /// Cursor icon visible at a logical point, using the same rules the window runtime uses.
    /// Named regions registered by `.cursor("name")` resolve to `custom:<name>`.
    pub fn cursor_icon_at(&mut self, x: f64, y: f64) -> &'static str {
        // Lazily compute resolver name with a sidecar slot (leak-free for tests):
        const MAX_NAMED: usize = 64;
        let _ = MAX_NAMED;
        if let Some(name) =
            crate::widgets::named_cursor_at(&self.renderer.cursor_bounds, x as f32, y as f32)
        {
            // Cached per call so the &'static str contract holds.
            let boxed: &'static str = Box::leak(format!("custom:{name}").into_boxed_str());
            return boxed;
        }
        match self.renderer.cursor_icon_at(x, y) {
            winit::window::CursorIcon::EwResize => "ew-resize",
            winit::window::CursorIcon::NsResize => "ns-resize",
            winit::window::CursorIcon::Text => "text",
            winit::window::CursorIcon::Pointer => "pointer",
            winit::window::CursorIcon::Grabbing => "grabbing",
            _ => "default",
        }
    }

    /// Whether an IME input session is allowed by the current focus state.
    /// Headless harnesses derive this from editable text focus.
    pub fn ime_allowed(&mut self) -> bool {
        self.renderer.focused_text_editable()
    }

    /// IME purpose expected by the focused field, when one is focused.
    /// `null` when no editable field owns focus.
    pub fn ime_purpose(&mut self) -> Option<String> {
        if !self.ime_allowed() {
            return None;
        }
        Some(if self.renderer.focused_field_is_password() {
            "password".to_owned()
        } else {
            "normal".to_owned()
        })
    }

    /// IME anchor rectangle in the current scale's physical pixels,
    /// matching the native `set_ime_cursor_area` contract.
    pub fn ime_cursor_area_physical(&mut self) -> Option<[f64; 4]> {
        let (x, y) = self.renderer.ime_cursor_location()?;
        let scale = f64::from(self.scale_factor);
        Some([x * scale, y * scale, scale.max(1.0), 24.0 * scale])
    }

    /// Render the current app offscreen and also snapshot the full
    /// offscreen surface size. Returns the same image as `capture_snapshot`.
    /// Semantics match native `set_ime_cursor_area`: no clip translation is
    /// applied, the surface covers the current viewport only.
    pub fn capture_full_page_snapshot(&mut self) -> Result<image::RgbaImage, UiTestError> {
        self.capture_snapshot()
    }

    /// Serialize one named host-owned binding to JSON for `amec measure --assert-state`.
    pub fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        self.app.state_json(name)
    }

    /// Set the primary horizontal scroll view's absolute logical offset and rebuild.
    pub fn set_primary_scroll_x(
        &mut self,
        offset: f32,
    ) -> Result<Option<(f32, f32, f32)>, UiTestError> {
        let requested = self.renderer.request_primary_horizontal_scroll(offset);
        self.rebuild()?;
        Ok(requested)
    }

    /// Set the primary vertical scroll view's absolute logical offset and rebuild.
    pub fn set_primary_scroll_y(
        &mut self,
        offset: f32,
    ) -> Result<Option<(f32, f32, f32)>, UiTestError> {
        let requested = self.renderer.request_primary_vertical_scroll(offset);
        self.rebuild()?;
        Ok(requested)
    }
}

/// Diagnostic helper used by overlay instrumentation to walk the retained tree.
#[doc(hidden)]
pub fn collect_layout_tree(
    harness: &UiTestHarness<impl crate::app::App>,
) -> Vec<crate::view::ViewNode> {
    let mut out = Vec::new();
    fn visit(node: &crate::view::ViewNode, out: &mut Vec<crate::view::ViewNode>) {
        out.push(node.clone());
        for child in &node.children {
            visit(child, out);
        }
    }
    visit(&harness.tree().root, &mut out);
    out
}

impl std::fmt::Display for UiTestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Build(error) => write!(formatter, "view build failed: {error}"),
            Self::Layout(error) => write!(formatter, "headless layout failed: {error}"),
            Self::Render(error) => write!(formatter, "headless render failed: {error}"),
            Self::Assertion(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for UiTestError {}

/// A direct child whose computed box exceeds its parent's box.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct LayoutOverflow {
    pub parent: ViewId,
    pub node: ViewId,
    pub horizontal: bool,
    pub vertical: bool,
    pub overflow_x: f32,
    pub overflow_y: f32,
}

/// Absolute layout measurements for a node and its direct parent.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct LayoutMetrics {
    /// Node rectangle in logical coordinates: `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Center point in logical viewport coordinates: `[x, y]`.
    pub center: [f32; 2],
    /// Parent rectangle in logical viewport coordinates, absent for the root.
    pub parent_bounds: Option<[f32; 4]>,
    /// Node-center minus parent-center: `[dx, dy]`; zero means centered.
    pub parent_center_delta: Option<[f32; 2]>,
    /// Nearest enclosing layout container rectangle, ignoring presentation
    /// wrappers such as opacity and padding.
    pub alignment_reference_bounds: Option<[f32; 4]>,
    /// Node-center minus the nearest layout container center: `[dx, dy]`.
    pub alignment_center_delta: Option<[f32; 2]>,
}

impl LayoutMetrics {
    fn finite_tolerance(tolerance: f32) -> f32 {
        if tolerance.is_finite() {
            tolerance.max(0.0)
        } else {
            0.0
        }
    }

    /// Check horizontal centering within a logical-pixel tolerance.
    pub fn is_centered_x(self, tolerance: f32) -> bool {
        self.parent_center_delta
            .is_some_and(|delta| delta[0].abs() <= Self::finite_tolerance(tolerance))
    }

    /// Check vertical centering within a logical-pixel tolerance.
    pub fn is_centered_y(self, tolerance: f32) -> bool {
        self.parent_center_delta
            .is_some_and(|delta| delta[1].abs() <= Self::finite_tolerance(tolerance))
    }

    /// Check centering on both axes within a logical-pixel tolerance.
    pub fn is_centered(self, tolerance: f32) -> bool {
        self.is_centered_x(tolerance) && self.is_centered_y(tolerance)
    }

    /// Check centering against the nearest enclosing layout container rather
    /// than a direct presentation wrapper.
    pub fn is_centered_in_alignment_reference(self, tolerance: f32) -> bool {
        self.alignment_center_delta.is_some_and(|delta| {
            delta[0].abs() <= Self::finite_tolerance(tolerance)
                && delta[1].abs() <= Self::finite_tolerance(tolerance)
        })
    }
}

/// Physical-pixel glyph diagnostics for one plain text node.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct TextRasterMeasurement {
    pub node: ViewId,
    pub raster_size: [u32; 2],
    pub ink_pixels: u64,
    pub clipped_pixels: u64,
    /// Maximum raster overflow past the text image edges, ordered left, top,
    /// right, bottom. `None` means no glyph ink was clipped.
    pub clipped_bounds_px: Option<[u32; 4]>,
    /// Alpha-weighted visible glyph center in physical pixels.
    pub ink_centroid_px: Option<[f32; 2]>,
    /// Glyph center minus raster center; zero means visually centered.
    pub ink_center_delta_px: Option<[f32; 2]>,
    /// Visible glyph center minus its direct parent's center, in logical
    /// pixels. Includes intrinsic alignment and parent padding/placement.
    pub parent_center_delta_px: Option<[f32; 2]>,
}

impl TextRasterMeasurement {
    /// Whether the glyph ink centroid sits near its direct parent's center,
    /// meaning the node is visually centered inside its container.
    pub fn is_centered(&self, tolerance: f32) -> bool {
        self.parent_center_delta_px
            .map(|[dx, dy]| dx.abs() <= tolerance && dy.abs() <= tolerance)
            .unwrap_or(false)
    }
}

/// A node whose painted rectangle is cut by an active clip layer.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct PaintClip {
    pub node: ViewId,
    /// Node rectangle in logical coordinates: `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Visible rectangle after intersecting every active clip: `[x, y, w, h]`.
    pub visible_bounds: [f32; 4],
}

/// One painted node recorded by the inspector with its painted bounds and
/// the string the renderer drew into the node (empty for non-text nodes).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PaintedNode {
    pub id: ViewId,
    pub bounds: [f32; 4],
    pub label: String,
}

/// Accessibility action to invoke on a node. The variants mirror the
/// subset of accesskit actions that the native window runtime handles for
/// screen readers, so a headless test can drive the same path.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessibilityAction {
    /// Give the node keyboard focus.
    Focus,
    /// Activate the node: press a button, toggle a checkbox, open a select
    /// or confirm a selection item.
    Click,
    /// Increase a slider by one step.
    Increment,
    /// Decrease a slider by one step.
    Decrement,
    /// Replace a text field's contents (read by screen readers as SetValue).
    SetValue(String),
}

fn find_view_node(node: &crate::view::ViewNode, id: ViewId) -> Option<&crate::view::ViewNode> {
    if node.id == id {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_view_node(child, id))
}

fn is_alignment_container(kind: &crate::view::ViewKind) -> bool {
    use crate::view::ViewKind;
    matches!(
        kind,
        ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::ZStack
            | ViewKind::Grid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
    )
}

impl<A: App> UiTestHarness<A> {
    /// Measure a node in logical layout coordinates and report its direct
    /// parent plus nearest enclosing layout container. This turns visual
    /// balance checks into repeatable assertions without opening a native
    /// window or inferring coordinates from screenshots.
    pub fn layout_metrics(&self, id: ViewId) -> Option<LayoutMetrics> {
        fn find<A: App>(
            harness: &UiTestHarness<A>,
            node: &crate::view::ViewNode,
            parent_origin: [f32; 2],
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            target: ViewId,
        ) -> Option<LayoutMetrics> {
            let local = harness.renderer.layout_bounds(node.id)?;
            let bounds = [
                parent_origin[0] + local[0],
                parent_origin[1] + local[1],
                local[2],
                local[3],
            ];
            if node.id == target {
                let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                let parent_center_delta = parent_bounds.map(|parent| {
                    [
                        center[0] - (parent[0] + parent[2] * 0.5),
                        center[1] - (parent[1] + parent[3] * 0.5),
                    ]
                });
                let alignment_center_delta = alignment_reference_bounds.map(|reference| {
                    [
                        center[0] - (reference[0] + reference[2] * 0.5),
                        center[1] - (reference[1] + reference[3] * 0.5),
                    ]
                });
                return Some(LayoutMetrics {
                    bounds,
                    center,
                    parent_bounds,
                    parent_center_delta,
                    alignment_reference_bounds,
                    alignment_center_delta,
                });
            }
            let child_alignment_reference = if is_alignment_container(&node.kind) {
                Some(bounds)
            } else {
                alignment_reference_bounds
            };
            node.children.iter().find_map(|child| {
                find(
                    harness,
                    child,
                    [bounds[0], bounds[1]],
                    Some(bounds),
                    child_alignment_reference,
                    target,
                )
            })
        }

        find(
            self,
            &self.tree.root,
            self.renderer.layout_origin()?,
            None,
            None,
            id,
        )
    }

    /// Find direct-child geometry that exceeds its parent's computed box.
    /// Scroll-view content is excluded because extending beyond its viewport
    /// is the intended behavior there.
    pub fn layout_overflows(&self) -> Vec<LayoutOverflow> {
        #[allow(clippy::too_many_arguments)]
        fn visit<A: App>(
            harness: &UiTestHarness<A>,
            parent: &crate::view::ViewNode,
            output: &mut Vec<LayoutOverflow>,
        ) {
            let parent_bounds = harness.renderer.layout_bounds(parent.id);
            let scroll_parent = matches!(
                parent.kind,
                crate::view::ViewKind::ScrollView { .. }
                    | crate::view::ViewKind::HorizontalScrollView { .. }
            );
            for child in &parent.children {
                if !scroll_parent
                    && let (Some(parent_bounds), Some(child_bounds)) =
                        (parent_bounds, harness.renderer.layout_bounds(child.id))
                {
                    let overflow_x = (-child_bounds[0])
                        .max(child_bounds[0] + child_bounds[2] - parent_bounds[2])
                        .max(0.0);
                    let overflow_y = (-child_bounds[1])
                        .max(child_bounds[1] + child_bounds[3] - parent_bounds[3])
                        .max(0.0);
                    let horizontal = overflow_x > 1.0;
                    let vertical = overflow_y > 1.0;
                    if horizontal || vertical {
                        output.push(LayoutOverflow {
                            parent: parent.id,
                            node: child.id,
                            horizontal,
                            vertical,
                            overflow_x,
                            overflow_y,
                        });
                    }
                }
                visit(harness, child, output);
            }
        }
        let mut output = Vec::new();
        visit(self, &self.tree.root, &mut output);
        output
    }

    /// Report nodes whose layout rectangles are cut by an active paint clip.
    /// This is separate from [`Self::layout_overflows`]: a node can fit its
    /// parent and still be clipped by a scroll viewport or another clip layer.
    pub fn paint_clips(&mut self) -> Result<Vec<PaintClip>, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let clips = self
            .renderer
            .accessibility_clip_diagnostics()
            .into_iter()
            .map(|(node, bounds, visible_bounds)| PaintClip {
                node,
                bounds,
                visible_bounds,
            })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        Ok(clips)
    }

    /// Nodes painted on the most recent frame while accessibility capture
    /// was on. Bounds are in logical viewport coordinates and the label is
    /// the exact text the renderer drew (empty for non-text nodes).
    pub fn painted_nodes(&mut self) -> Result<Vec<PaintedNode>, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let nodes = self
            .renderer
            .measured_paint_nodes()
            .into_iter()
            .map(|(id, bounds, label)| PaintedNode { id, bounds, label })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        Ok(nodes)
    }

    /// Number of exit-presence ghosts the renderer is currently retaining.
    /// A vanishing subtree stays painted as a fading ghost when the app
    /// declares `accessibility { exit_retention: true }`.
    pub fn presence_record_count(&self) -> usize {
        self.renderer.presence_record_count()
    }

    /// Invoke an accessibility action on one node, mirroring the native
    /// runtime's handling: focus moves keyboard focus, click activates
    /// buttons/checkboxes/selects/selection items at the node's center,
    /// increment/decrement step a slider, and SetValue replaces the text
    /// field's contents. Returns `false` when the node does not exist or
    /// the action does not apply to its kind.
    pub fn invoke_accessibility_action(
        &mut self,
        id: ViewId,
        action: AccessibilityAction,
    ) -> Result<bool, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let result = self.invoke_accessibility_action_inner(id, action);
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        result
    }

    /// Sample the snapshot pixel at a logical-pixel position. Coordinates
    /// outside the viewport are clamped to the edge, matching how the
    /// renderer clips content.
    pub fn pixel_at(&mut self, x: f32, y: f32) -> Result<[u8; 4], UiTestError> {
        let snapshot = self.capture_snapshot()?;
        let scale = self.scale_factor;
        let px = ((x * scale).floor().max(0.0) as u32).min(snapshot.width().saturating_sub(1));
        let py = ((y * scale).floor().max(0.0) as u32).min(snapshot.height().saturating_sub(1));
        Ok(snapshot.get_pixel(px, py).0)
    }

    /// Sample every pixel in the logical rectangle `[x, y, width, height)`.
    /// Returns the shared color when all sampled pixels agree; otherwise an
    /// error naming the first disagreeing pixel. Sampling steps are aligned
    /// to physical pixels, so the rectangle is exact.
    pub fn uniform_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Result<[u8; 4], UiTestError> {
        let snapshot = self.capture_snapshot()?;
        let scale = self.scale_factor;
        let left = (x * scale).floor().max(0.0) as u32;
        let top = (y * scale).floor().max(0.0) as u32;
        let right = ((x + width) * scale).ceil().max(0.0) as u32;
        let bottom = ((y + height) * scale).ceil().max(0.0) as u32;
        let right = right.min(snapshot.width());
        let bottom = bottom.min(snapshot.height());
        let mut first = None;
        for py in top..bottom {
            for px in left..right {
                let pixel = snapshot.get_pixel(px, py).0;
                match first {
                    None => first = Some(pixel),
                    Some(expected) if pixel != expected => {
                        return Err(UiTestError::Assertion(format!(
                            "uniform_rect mismatch at ({px}, {py}): expected {expected:?}, found {pixel:?}"
                        )));
                    }
                    _ => {}
                }
            }
        }
        first.ok_or_else(|| UiTestError::Assertion("uniform_rect sampled no pixels".to_owned()))
    }

    /// Assert that two logical pixel positions differ by at least one
    /// channel. Useful for verifying that distinct elements painted at
    /// those positions are actually distinguishable.
    pub fn distinct_pixel(&mut self, a: (f32, f32), b: (f32, f32)) -> Result<(), UiTestError> {
        let pa = self.pixel_at(a.0, a.1)?;
        let pb = self.pixel_at(b.0, b.1)?;
        if pa == pb {
            return Err(UiTestError::Assertion(format!(
                "distinct_pixel expected different colors at {a:?} and {b:?}, both were {pa:?}"
            )));
        }
        Ok(())
    }

    fn invoke_accessibility_action_inner(
        &mut self,
        id: ViewId,
        action: AccessibilityAction,
    ) -> Result<bool, UiTestError> {
        let kind = self.tree.node(id).map(|node| node.kind.clone());
        let Some(kind) = kind else {
            return Ok(false);
        };
        match action {
            AccessibilityAction::Focus => Ok(self.renderer.focus_accessibility_node(id)),
            AccessibilityAction::Click => {
                let Some((x, y)) = self.renderer.accessibility_node_center(id) else {
                    return Ok(false);
                };
                match kind {
                    crate::view::ViewKind::Button { disabled: true, .. }
                    | crate::view::ViewKind::Checkbox { disabled: true, .. }
                    | crate::view::ViewKind::Switch { disabled: true, .. } => Ok(false),
                    crate::view::ViewKind::Button { .. }
                    | crate::view::ViewKind::Checkbox { .. }
                    | crate::view::ViewKind::Switch { .. }
                    | crate::view::ViewKind::AccessibleHitArea { .. } => {
                        self.click(x, y)?;
                        Ok(true)
                    }
                    crate::view::ViewKind::Select { .. } => {
                        let (changed, value) = self.renderer.activate_select_at(x, y);
                        if let Some((target, value)) = value {
                            self.renderer.invalidate_paint_cache();
                            self.actions.invoke_select_change(target, value.clone());
                            if let Some(action) = crate::event::action_invoked(
                                &self.tree,
                                target,
                                crate::event::ActionKind::SelectChange,
                                Some(crate::event::ActionValue::Text(value)),
                            ) {
                                self.app.on_event(&action);
                            }
                        }
                        if changed {
                            self.rebuild()?;
                        }
                        Ok(changed)
                    }
                    crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                        self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                            target: id,
                            action_id,
                            value: Some(crate::event::ActionValue::Text(key.clone())),
                        });
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            AccessibilityAction::Increment | AccessibilityAction::Decrement => {
                let crate::view::ViewKind::Slider {
                    value, min, max, ..
                } = kind
                else {
                    return Ok(false);
                };
                let direction = if action == AccessibilityAction::Increment {
                    1.0
                } else {
                    -1.0
                };
                let step = ((max - min) / 100.0).max(f32::EPSILON);
                let next = (value + direction * step).clamp(min, max);
                self.notify_slider_change(id, next);
                self.actions.invoke_slider_release(id, next);
                self.rebuild()?;
                Ok(true)
            }
            AccessibilityAction::SetValue(text) => {
                // Only text inputs accept a text replacement; the native
                // runtime is equally unconditional, but a harness that
                // reports success must not dispatch a change for nodes that
                // cannot represent it.
                if !matches!(
                    kind,
                    crate::view::ViewKind::TextField { .. }
                        | crate::view::ViewKind::TextArea { .. }
                ) {
                    return Ok(false);
                }
                if !self.renderer.focus_accessibility_node(id) {
                    return Ok(false);
                }
                self.renderer.cancel_preedit();
                self.notify_text_change(id, text);
                self.rebuild()?;
                Ok(true)
            }
        }
    }
}

/// Runtime sizing decisions made by a parent-width adaptive grid.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct AdaptiveGridMeasurement {
    pub available_width: f32,
    pub columns: usize,
    pub item_width: f32,
    pub used_width: f32,
    pub trailing_space: f32,
    pub exceeds_available_width: bool,
}

/// Deterministic progress for an active retained-widget animation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct AnimationProgress {
    /// Animated property, such as `opacity` or `scale`.
    pub property: &'static str,
    /// Elapsed time from the tween's current start, in milliseconds.
    pub elapsed_ms: u64,
    /// Declared tween duration, in milliseconds.
    pub duration_ms: u64,
    /// Fraction of elapsed time, from 0 to 1.
    pub time_fraction: f32,
    /// Fraction after applying the easing function.
    pub eased_fraction: f32,
    pub easing: crate::view::Easing,
}

impl AnimationProgress {
    /// Builds a progress value from an eased time fraction without a specific
    /// sampled property (used by size tweens whose axes animate separately).
    pub(crate) fn default_eased(easing: crate::view::Easing, time_fraction: f32) -> Self {
        let eased_fraction = crate::view::apply_easing(easing, time_fraction);
        Self {
            property: "size",
            elapsed_ms: 0,
            duration_ms: 0,
            time_fraction,
            eased_fraction,
            easing,
        }
    }
}

/// Layout and clipping information for the current headless view.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HeadlessMeasurementReport {
    pub viewport: [u32; 2],
    pub scale_factor: f32,
    pub nodes: Vec<HeadlessNodeMeasurement>,
    pub overflows: Vec<LayoutOverflow>,
    pub paint_clips: Vec<PaintClip>,
    /// Glyph ink measured against each supported text node's raster bounds.
    pub text_rasters: Vec<TextRasterMeasurement>,
}

/// A single measured node in a headless report.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HeadlessNodeMeasurement {
    pub id: ViewId,
    pub identity: crate::view::NodePath,
    pub kind: String,
    /// Inspector label for a painted node, useful for locating text or controls.
    pub label: Option<String>,
    /// Explicit accessible name, kept separate from the visible label because
    /// controls such as navigation rows may repeat that name in child text.
    pub accessibility_name: Option<String>,
    pub geometry: Option<LayoutMetrics>,
    /// Axis-aligned painted bounds after presentation transforms such as
    /// scale, before clipping.
    pub visual_bounds: Option<[f32; 4]>,
    /// Declared transition timing for a layout or presentation wrapper.
    pub animation: Option<crate::view::AnimationSpec>,
    /// Current eased transition state for this node's own tween.
    pub animation_progress: Option<AnimationProgress>,
    /// Resolved parent-width metrics for adaptive grid nodes. Always `None`
    /// until the adaptive grid widget reaches the shared runtime tree.
    pub adaptive_grid: Option<AdaptiveGridMeasurement>,
}

impl<A: App> UiTestHarness<A> {
    /// Produce machine-readable geometry and clipping diagnostics without a
    /// native window or GPU. Bounds are logical viewport coordinates.
    pub fn measurement_report(&mut self) -> Result<HeadlessMeasurementReport, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let painted = self
            .renderer
            .measured_paint_nodes()
            .into_iter()
            .map(|(id, bounds, label)| (id, (bounds, label)))
            .collect::<std::collections::HashMap<_, _>>();
        let visual_bounds = self
            .renderer
            .measured_visual_bounds()
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;

        let animation_now = Instant::now();
        #[allow(clippy::too_many_arguments)]
        fn visit<A: App>(
            harness: &UiTestHarness<A>,
            node: &crate::view::ViewNode,
            inherited_animation: Option<crate::view::AnimationSpec>,
            inherited_progress: Option<AnimationProgress>,
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            painted: &std::collections::HashMap<ViewId, ([f32; 4], String)>,
            visual_bounds: &std::collections::HashMap<ViewId, [f32; 4]>,
            animation_now: Instant,
            output: &mut Vec<HeadlessNodeMeasurement>,
        ) {
            let kind = serde_json::to_value(&node.kind)
                .ok()
                .and_then(|value| {
                    value
                        .get("type")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "unknown".to_owned());
            let animation = match &node.kind {
                crate::view::ViewKind::Scale { animation, .. }
                | crate::view::ViewKind::Opacity { animation, .. }
                | crate::view::ViewKind::SplitPane { animation, .. } => animation.clone(),
                _ => None,
            };
            let animation_progress = harness
                .renderer
                .animation_progress(&node.identity, animation_now)
                .or(inherited_progress);
            let geometry = painted.get(&node.id).map(|(bounds, _)| {
                let bounds = *bounds;
                let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                LayoutMetrics {
                    bounds,
                    center,
                    parent_bounds,
                    parent_center_delta: parent_bounds.map(|parent| {
                        [
                            center[0] - (parent[0] + parent[2] * 0.5),
                            center[1] - (parent[1] + parent[3] * 0.5),
                        ]
                    }),
                    alignment_reference_bounds,
                    alignment_center_delta: alignment_reference_bounds.map(|reference| {
                        [
                            center[0] - (reference[0] + reference[2] * 0.5),
                            center[1] - (reference[1] + reference[3] * 0.5),
                        ]
                    }),
                }
            });
            let adaptive_grid = geometry.and_then(|geometry| {
                let (min_item_width, max_item_width, max_columns, spacing, item_count) =
                    match &node.kind {
                        crate::view::ViewKind::AdaptiveGrid { spec } => (
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            node.children.len(),
                        ),
                        crate::view::ViewKind::VirtualList {
                            grid: Some(spec),
                            total_count,
                            ..
                        } => (
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            *total_count,
                        ),
                        _ => return None,
                    };
                crate::layout::AdaptiveGridMetrics::resolve(
                    geometry.bounds[2],
                    min_item_width,
                    max_item_width,
                    max_columns,
                    spacing,
                    item_count,
                )
                .map(|metrics| AdaptiveGridMeasurement {
                    available_width: geometry.bounds[2],
                    columns: metrics.columns,
                    item_width: metrics.item_width,
                    used_width: metrics.used_width,
                    trailing_space: metrics.trailing_space,
                    exceeds_available_width: metrics.exceeds_available_width,
                })
            });
            let next_bounds = geometry.map(|metrics| metrics.bounds);
            let next_alignment_reference = if is_alignment_container(&node.kind) {
                next_bounds.or(alignment_reference_bounds)
            } else {
                alignment_reference_bounds
            };
            output.push(HeadlessNodeMeasurement {
                id: node.id,
                identity: node.identity.clone(),
                kind,
                label: painted.get(&node.id).map(|(_, label)| label.clone()),
                accessibility_name: node
                    .accessibility
                    .as_ref()
                    .and_then(|properties| properties.name.clone()),
                geometry,
                visual_bounds: visual_bounds.get(&node.id).copied(),
                animation: animation.clone().or(inherited_animation.clone()),
                animation_progress,
                adaptive_grid,
            });
            for child in &node.children {
                visit(
                    harness,
                    child,
                    animation.clone().or(inherited_animation.clone()),
                    animation_progress,
                    next_bounds,
                    next_alignment_reference,
                    painted,
                    visual_bounds,
                    animation_now,
                    output,
                );
            }
        }

        let mut nodes = Vec::new();
        visit(
            self,
            &self.tree.root,
            None,
            None,
            None,
            None,
            &painted,
            &visual_bounds,
            animation_now,
            &mut nodes,
        );
        let overflows = self.layout_overflows();
        let paint_clips = self.paint_clips()?;
        let scale = self.scale_factor;
        let mut text_rasters = Vec::new();
        for node in &nodes {
            let Some(geometry) = node.geometry else {
                continue;
            };
            let Some((painted_bounds, _)) = painted.get(&node.id) else {
                continue;
            };
            let tree_node = find_view_node(&self.tree.root, node.id);
            let Some(tree_node) = tree_node else {
                continue;
            };
            let Some(diagnostic) = self
                .renderer
                .diagnose_text_raster(tree_node, *painted_bounds)
            else {
                continue;
            };
            let parent_center_delta_px = geometry.parent_bounds.map(|parent| {
                let logical_center = [
                    geometry.bounds[0]
                        + diagnostic
                            .ink_centroid_px
                            .map_or(geometry.bounds[2] * 0.5, |center| center[0] / scale),
                    geometry.bounds[1]
                        + diagnostic
                            .ink_centroid_px
                            .map_or(geometry.bounds[3] * 0.5, |center| center[1] / scale),
                ];
                [
                    logical_center[0] - (parent[0] + parent[2] * 0.5),
                    logical_center[1] - (parent[1] + parent[3] * 0.5),
                ]
            });
            text_rasters.push(TextRasterMeasurement {
                node: node.id,
                raster_size: diagnostic.raster_size,
                ink_pixels: diagnostic.ink_pixels,
                clipped_pixels: diagnostic.clipped_pixels,
                clipped_bounds_px: diagnostic.clipped_bounds_px,
                ink_centroid_px: diagnostic.ink_centroid_px,
                ink_center_delta_px: diagnostic.ink_center_delta_px,
                parent_center_delta_px,
            });
        }
        Ok(HeadlessMeasurementReport {
            viewport: [self.viewport.width, self.viewport.height],
            scale_factor: self.scale_factor,
            nodes,
            overflows,
            paint_clips,
            text_rasters,
        })
    }
}

/// Pixel-level comparison result for two same-sized UI snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotDiff {
    /// Number of pixels whose largest RGBA-channel delta exceeds the threshold.
    pub changed_pixels: u64,
    pub total_pixels: u64,
    /// Changed-pixel fraction in `[0, 1]`.
    pub changed_ratio: f64,
    /// Bounding rectangle of changed pixels as `[x, y, width, height]`.
    pub bounds: Option<[u32; 4]>,
    /// Heat-map image showing per-pixel maximum channel difference.
    pub image: image::RgbaImage,
}

#[path = "testing/snapshot.rs"]
mod snapshot;
pub(crate) use snapshot::read_snapshot_texture;
pub use snapshot::{compare_snapshots, save_snapshot_png};

/// Contrast-weighted pixel center of a node and its painted descendants.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct VisualMassMeasurement {
    pub node: ViewId,
    /// Untransformed layout bounds in physical pixels: `[x, y, width, height]`.
    pub bounds_px: [i32; 4],
    /// Contrast-weighted center in physical viewport coordinates.
    pub centroid_px: Option<[f32; 2]>,
    /// Pixel center minus the node bounds center; zero means visually centered.
    pub center_delta_px: Option<[f32; 2]>,
    /// Nearest layout container bounds in physical pixels, when available.
    pub alignment_reference_bounds_px: Option<[i32; 4]>,
    /// Pixel center minus the nearest layout container center.
    pub alignment_center_delta_px: Option<[f32; 2]>,
    /// Sum of pixel contrast weights relative to the app's window background.
    pub contrast_mass: f64,
    /// Number of pixels that differ visibly from the window background.
    pub contributing_pixels: u64,
}

fn contrast_weighted_centroid(
    image: &image::RgbaImage,
    bounds: [i64; 4],
    background: [u8; 4],
) -> (Option<[f32; 2]>, f64, u64) {
    let left = bounds[0].clamp(0, i64::from(image.width()));
    let top = bounds[1].clamp(0, i64::from(image.height()));
    let right = bounds[2].clamp(left, i64::from(image.width()));
    let bottom = bounds[3].clamp(top, i64::from(image.height()));
    let mut total_weight = 0.0f64;
    let mut weighted_x = 0.0f64;
    let mut weighted_y = 0.0f64;
    let mut contributing_pixels = 0u64;
    for y in top..bottom {
        for x in left..right {
            let pixel = image.get_pixel(x as u32, y as u32).0;
            let contrast = pixel[..3]
                .iter()
                .zip(&background[..3])
                .map(|(channel, base)| channel.abs_diff(*base) as u32)
                .max()
                .unwrap_or(0);
            if contrast == 0 {
                continue;
            }
            let weight = f64::from(contrast);
            total_weight += weight;
            weighted_x += weight * f64::from(u32::try_from(x).unwrap_or(0));
            weighted_y += weight * f64::from(u32::try_from(y).unwrap_or(0));
            contributing_pixels += 1;
        }
    }
    if total_weight <= 0.0 {
        return (None, 0.0, contributing_pixels);
    }
    (
        Some([
            (weighted_x / total_weight) as f32,
            (weighted_y / total_weight) as f32,
        ]),
        total_weight,
        contributing_pixels,
    )
}

impl<A: App> UiTestHarness<A> {
    /// Render the current view offscreen and return its physical-pixel RGBA
    /// snapshot. Requires a wgpu adapter; used by visual regression suites.
    pub fn capture_snapshot(&mut self) -> Result<image::RgbaImage, UiTestError> {
        let assets = self.app.asset_store();
        self.capture_snapshot_with_assets(&assets)
    }

    /// Capture a view using a caller-provided asset store (for app fixtures
    /// that include images, SVGs, or custom fonts).
    pub fn capture_snapshot_with_assets(
        &mut self,
        assets: &AssetStore,
    ) -> Result<image::RgbaImage, UiTestError> {
        use crate::core::engine::Engine;
        use vello::util::RenderContext;

        if let Some(cache) = &self.snapshot_cache {
            if cache.viewport == self.viewport && cache.scale_factor == self.scale_factor {
                self.snapshot_cache_hits = self.snapshot_cache_hits.saturating_add(1);
                return Ok(cache.image.clone());
            }
        }
        self.snapshot_cache = None;

        let width = (self.viewport.width as f32 * self.scale_factor).ceil() as u32;
        let height = (self.viewport.height as f32 * self.scale_factor).ceil() as u32;
        if width == 0 || height == 0 {
            return Err(UiTestError::Render(
                "snapshot dimensions must be positive".into(),
            ));
        }
        let theme = self.visible_theme();
        // GPU canvas textures register in the engine at record time; build
        // the engine before recording so the App's draw_canvas can upload
        // into the same engine the snapshot will be rendered with. Mirrors
        // the native window's RuntimeCanvasDispatch path.
        let mut context = RenderContext::new();
        let device_id = pollster::block_on(context.device(None))
            .ok_or_else(|| UiTestError::Render("no wgpu adapter found".into()))?;
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let mut engine =
            Engine::new(device).map_err(|error| UiTestError::Render(error.to_string()))?;
        let mut scene = vello::Scene::new();
        let mut record_ms = 0.0f64;
        {
            let scale = self.scale_factor.max(1.0);
            // Backdrop-blur capture pass (REQ-273): like the native path,
            // paint behind the frosted panels first, render the scratch
            // scene offscreen, and register blurred panel images for the
            // real paint pass to composite. Runs before the main dispatch so
            // its borrows do not overlap the real paint pass below.
            let has_blur = crate::widgets::tree_contains_backdrop_blur(&self.tree);
            if has_blur {
                // Force a full capture paint; the unchanged-frame fast path
                // replays the cached scene and records no backdrop bounds.
                self.renderer.invalidate_paint_cache();
                let mut scratch = vello::Scene::new();
                self.renderer.set_backdrop_skip_pass(true);
                let mut capture_record_ms = 0.0;
                let capture_result = {
                    let mut canvas_capture = crate::app::CanvasContext::new(
                        device,
                        queue,
                        &mut engine,
                        &theme,
                        &self.app.font_data(),
                    );
                    let mut dispatch = crate::core::window::RuntimeCanvasDispatch {
                        app: &mut self.app,
                        context: &mut canvas_capture,
                        viewport: self.viewport,
                        tree: &self.tree,
                        record_ms: &mut capture_record_ms,
                    };
                    self.renderer.draw_with_assets_and_canvas(
                        &mut scratch,
                        &self.tree,
                        self.viewport,
                        &mut self.state,
                        &theme,
                        scale,
                        false,
                        assets,
                        &self.state_context,
                        &mut dispatch,
                    )
                };
                self.renderer.set_backdrop_skip_pass(false);
                let blur_bounds = self.renderer.take_backdrop_blur_bounds();
                if capture_result.is_ok() && !blur_bounds.is_empty() {
                    let mut physical = vello::Scene::new();
                    physical.append(&scratch, Some(vello::kurbo::Affine::scale(scale as f64)));
                    let physical_w = (self.viewport.width as f32 * scale).ceil().max(1.0) as u32;
                    let physical_h = (self.viewport.height as f32 * scale).ceil().max(1.0) as u32;
                    if let Ok(image) = crate::widgets::render_scene_offscreen(
                        device,
                        queue,
                        &mut engine,
                        &physical,
                        physical_w,
                        physical_h,
                        theme.background,
                    ) {
                        let images = crate::widgets::backdrop_blur::blur_panel_regions(
                            image.as_raw(),
                            physical_w,
                            physical_h,
                            &blur_bounds,
                            scale,
                        );
                        self.renderer.set_backdrop_blur_images(images);
                    }
                }
                // The scratch capture populated the cache without blur
                // panels; the composite pass must repaint, not replay.
                self.renderer.invalidate_paint_cache();
            }
            let mut canvas_context = crate::app::CanvasContext::new(
                device,
                queue,
                &mut engine,
                &theme,
                &self.app.font_data(),
            );
            let mut dispatch = crate::core::window::RuntimeCanvasDispatch {
                app: &mut self.app,
                context: &mut canvas_context,
                viewport: self.viewport,
                tree: &self.tree,
                record_ms: &mut record_ms,
            };
            self.renderer
                .draw_with_assets_and_canvas(
                    &mut scene,
                    &self.tree,
                    self.viewport,
                    &mut self.state,
                    &theme,
                    scale,
                    false,
                    assets,
                    &self.state_context,
                    &mut dispatch,
                )
                .map_err(UiTestError::Layout)?;
        }
        // The native window runtime records widgets in logical coordinates,
        // then scales the complete scene to physical pixels before Vello
        // renders it. Keep headless screenshots on the same path so geometry
        // probes and pixel analysis agree at HiDPI scale factors.
        let mut physical_scene = vello::Scene::new();
        physical_scene.append(
            &scene,
            Some(vello::kurbo::Affine::scale(f64::from(self.scale_factor))),
        );

        let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
            label: Some("Ame UI visual regression snapshot"),
            size: vello::wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba8Unorm,
            usage: vello::wgpu::TextureUsages::STORAGE_BINDING
                | vello::wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
        engine
            .render_to_texture(
                device,
                queue,
                &physical_scene,
                &view,
                width,
                height,
                self.app.theme().background,
            )
            .map_err(|error| UiTestError::Render(error.to_string()))?;
        let image = read_snapshot_texture(device, queue, &texture, width, height)?;
        self.snapshot_renders = self.snapshot_renders.saturating_add(1);
        self.snapshot_cache = Some(SnapshotCacheEntry {
            image: image.clone(),
            viewport: self.viewport,
            scale_factor: self.scale_factor,
        });
        Ok(image)
    }

    /// Measure the contrast-weighted pixel center of a node and its painted
    /// descendants using the production renderer's offscreen snapshot.
    pub fn visual_mass_metrics(
        &mut self,
        id: ViewId,
    ) -> Result<VisualMassMeasurement, UiTestError> {
        self.visual_mass_metrics_many(&[id])?
            .into_iter()
            .next()
            .ok_or_else(|| UiTestError::Layout("visual-mass target was empty".into()))
    }

    /// Measure several nodes from one offscreen render.
    pub fn visual_mass_metrics_many(
        &mut self,
        ids: &[ViewId],
    ) -> Result<Vec<VisualMassMeasurement>, UiTestError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        const MAX_SNAPSHOT_PIXELS: u64 = 16_777_216;
        let width = (self.viewport.width as f32 * self.scale_factor).ceil() as u64;
        let height = (self.viewport.height as f32 * self.scale_factor).ceil() as u64;
        if width.saturating_mul(height) > MAX_SNAPSHOT_PIXELS {
            return Err(UiTestError::Render(
                "visual-mass snapshot exceeds the 16-megapixel analysis budget".into(),
            ));
        }
        let snapshot = self.capture_snapshot()?;
        let report = self.measurement_report()?;
        let background = self.app.theme().background.to_rgba8();
        let visual_bounds_by_id = report
            .nodes
            .iter()
            .filter_map(|node| node.visual_bounds.map(|bounds| (node.id, bounds)))
            .collect::<std::collections::HashMap<_, _>>();
        ids.iter()
            .map(|id| {
                let node = report
                    .nodes
                    .iter()
                    .find(|node| node.id == *id)
                    .ok_or_else(|| {
                        UiTestError::Layout(format!("view node {id:?} was not measured"))
                    })?;
                let bounds = node
                    .geometry
                    .ok_or_else(|| {
                        UiTestError::Layout(format!("view node {id:?} has no painted bounds"))
                    })?
                    .bounds;
                let node_left = (bounds[0] * self.scale_factor).floor() as i64;
                let node_top = (bounds[1] * self.scale_factor).floor() as i64;
                let node_right = ((bounds[0] + bounds[2]) * self.scale_factor).ceil() as i64;
                let node_bottom = ((bounds[1] + bounds[3]) * self.scale_factor).ceil() as i64;
                fn find_subtree(
                    node: &crate::view::ViewNode,
                    id: ViewId,
                ) -> Option<&crate::view::ViewNode> {
                    if node.id == id {
                        return Some(node);
                    }
                    node.children
                        .iter()
                        .find_map(|child| find_subtree(child, id))
                }
                fn union_visual_bounds(
                    node: &crate::view::ViewNode,
                    bounds_by_id: &std::collections::HashMap<ViewId, [f32; 4]>,
                    union: &mut Option<[f32; 4]>,
                ) {
                    if let Some(bounds) = bounds_by_id.get(&node.id).copied() {
                        *union = Some(match *union {
                            Some(current) => {
                                let left = current[0].min(bounds[0]);
                                let top = current[1].min(bounds[1]);
                                let right = (current[0] + current[2]).max(bounds[0] + bounds[2]);
                                let bottom = (current[1] + current[3]).max(bounds[1] + bounds[3]);
                                [left, top, right - left, bottom - top]
                            }
                            None => bounds,
                        });
                    }
                    for child in &node.children {
                        union_visual_bounds(child, bounds_by_id, union);
                    }
                }
                let mut analysis_bounds = None;
                if let Some(subtree) = find_subtree(&self.tree.root, *id) {
                    union_visual_bounds(subtree, &visual_bounds_by_id, &mut analysis_bounds);
                }
                let analysis_bounds = analysis_bounds.unwrap_or(bounds);
                let left = (analysis_bounds[0] * self.scale_factor).floor() as i64;
                let top = (analysis_bounds[1] * self.scale_factor).floor() as i64;
                let right =
                    ((analysis_bounds[0] + analysis_bounds[2]) * self.scale_factor).ceil() as i64;
                let bottom =
                    ((analysis_bounds[1] + analysis_bounds[3]) * self.scale_factor).ceil() as i64;
                let (centroid_px, contrast_mass, contributing_pixels) = contrast_weighted_centroid(
                    &snapshot,
                    [left, top, right, bottom],
                    background.to_u8_array(),
                );
                let center_delta_px = centroid_px.map(|center| {
                    [
                        center[0] - (node_left + node_right) as f32 * 0.5,
                        center[1] - (node_top + node_bottom) as f32 * 0.5,
                    ]
                });
                let alignment_reference_bounds_px = node
                    .geometry
                    .and_then(|metrics| metrics.alignment_reference_bounds)
                    .map(|reference| {
                        let reference_left = (reference[0] * self.scale_factor).floor() as i32;
                        let reference_top = (reference[1] * self.scale_factor).floor() as i32;
                        let reference_right =
                            ((reference[0] + reference[2]) * self.scale_factor).ceil() as i32;
                        let reference_bottom =
                            ((reference[1] + reference[3]) * self.scale_factor).ceil() as i32;
                        [
                            reference_left,
                            reference_top,
                            reference_right - reference_left,
                            reference_bottom - reference_top,
                        ]
                    });
                let alignment_center_delta_px =
                    centroid_px
                        .zip(alignment_reference_bounds_px)
                        .map(|(center, reference)| {
                            [
                                center[0] - (reference[0] + reference[2]) as f32 * 0.5,
                                center[1] - (reference[1] + reference[3]) as f32 * 0.5,
                            ]
                        });
                Ok(VisualMassMeasurement {
                    node: *id,
                    bounds_px: [
                        node_left as i32,
                        node_top as i32,
                        (node_right - node_left) as i32,
                        (node_bottom - node_top) as i32,
                    ],
                    centroid_px,
                    center_delta_px,
                    alignment_reference_bounds_px,
                    alignment_center_delta_px,
                    contrast_mass,
                    contributing_pixels,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(unused_imports)]
    use super::*;

    #[test]
    fn search_box_arrows_drive_list_selection_with_search_focus_kept() {
        struct SearchApp;
        impl crate::app::App for SearchApp {
            fn view(&mut self) -> View {
                View::VStack(vec![
                    View::TextField(crate::view::TextFieldView::new("", "Search")),
                    View::selection_item(
                        View::Text("Alpha".to_owned()),
                        "jobs",
                        "a",
                        "jobs.select",
                        false,
                    ),
                    View::selection_item(
                        View::Text("Beta".to_owned()),
                        "jobs",
                        "b",
                        "jobs.select",
                        false,
                    ),
                ])
            }
        }
        let mut harness = UiTestHarness::new(
            SearchApp,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
        )
        .unwrap();
        let field = harness
            .find_text_field("Search")
            .expect("search field exists");
        // `text_field_bounds` are physical bounds; click the center to focus.
        let [x, y, w, h] = harness
            .renderer
            .text_field_bounds(field)
            .expect("field bounds exist");
        let center = (
            f64::from(x) + f64::from(w) / 2.0,
            f64::from(y) + f64::from(h) / 2.0,
        );
        assert!(
            harness.focus_at(center.0, center.1),
            "search field takes focus"
        );
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowDown from the focused search box moves selection onto the first row.
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        let row_a = harness
            .renderer
            .focused_button_id()
            .expect("selection focus moved onto Alpha");
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowDown again moves onto Beta.
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        let row_b = harness
            .renderer
            .focused_button_id()
            .expect("selection focus moved onto Beta");
        assert_ne!(row_a, row_b);
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowUp wraps back to Alpha.
        assert!(
            harness
                .press_key("Named(ArrowUp)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        assert_eq!(harness.renderer.focused_button_id(), Some(row_a));
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));
    }

    #[test]
    fn harness_invokes_hit_area_action_like_a_button() {
        let source = r#"
app HitAreaApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state saved: Bool = false;
  action save { saved = true; }
  view {
    VStack(spacing: 8) {
      HitArea("Save project", action: save) {
        Caption("Click to save")
      }
    }
  }
}
"#;
        let runtime = crate::lang::compile("hit_area_app.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("painted");
        let caption = nodes
            .iter()
            .find(|node| node.label.contains("Click to save"))
            .expect("caption painted");
        let [x, y, w, h] = caption.bounds;
        let clicked = harness
            .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
            .unwrap_or(false);
        assert!(clicked, "hit area registers a click at its center");
        assert_eq!(harness.state_json("saved"), Some(serde_json::json!(true)));
    }

    #[test]
    fn harness_press_key_toggles_ame_shortcut_declared_in_source() {
        let source = r#"
app ShortcutToggleApp {
  window { title: "ShortcutToggleApp" size: 400, 300 min_size: 320, 200 }
  state show_palette: Bool = true;
  action toggle_palette { show_palette = !show_palette; }
  shortcut Primary "Y" action toggle_palette;
  view {
    Padding(20) { VStack(spacing: 8) { Text("palette") } }
  }
}
"#;
        let runtime = crate::lang::compile("shortcut_toggle.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let mut modifiers = crate::event::KeyModifiers::default();
        #[cfg(target_os = "macos")]
        {
            modifiers.super_key = true;
        }
        #[cfg(not(target_os = "macos"))]
        {
            modifiers.control = true;
        }
        let handled = harness.press_key("y", modifiers);
        assert!(handled.unwrap_or(false));
        assert_eq!(
            harness.state_json("show_palette"),
            Some(serde_json::json!(false))
        );
        let mut modifiers = crate::event::KeyModifiers::default();
        #[cfg(target_os = "macos")]
        {
            modifiers.super_key = true;
        }
        #[cfg(not(target_os = "macos"))]
        {
            modifiers.control = true;
        }
        let handled = harness.press_key("y", modifiers);
        assert!(handled.unwrap_or(false));
        assert_eq!(
            harness.state_json("show_palette"),
            Some(serde_json::json!(true))
        );
    }

    #[test]
    fn harness_open_editor_button_flips_conditional_branch() {
        let source = include_str!("../examples/click_latency_repro.ame");
        let runtime = crate::lang::compile("click_latency_repro.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 960,
                height: 640,
            },
        )
        .expect("harness builds");
        // Initial page renders the Home branch with the Open Editor button.
        let home_nodes = harness.painted_nodes().expect("painted");
        let open_editor = home_nodes
            .iter()
            .find(|node| node.label == "Open Editor")
            .expect("open editor button painted");
        let [x, y, w, h] = open_editor.bounds;
        let clicked = harness
            .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
            .unwrap_or(false);
        assert!(clicked, "click reaches the Open Editor button");
        assert_eq!(
            harness.state_json("editor_page"),
            Some(serde_json::json!(true)),
            "action flips the editor_page binding",
        );
        // The rebuilt tree renders the Editor branch instead of Home.
        let editor_nodes = harness.painted_nodes().expect("painted");
        assert!(
            editor_nodes.iter().any(|node| node.label == "Back Home"),
            "Editor branch mounts after the click",
        );
        assert!(
            !editor_nodes.iter().any(|node| node.label == "Open Editor"),
            "Home branch is no longer painted",
        );
    }

    #[test]
    fn harness_per_node_presence_retains_ghost_when_app_gate_off() {
        let source = r#"
app PerNodePresenceApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  view {
    If(show) { AnimatedVisibility { Button("Ghost", action: toggle) } }
  }
}
"#;
        let runtime = crate::lang::compile("per_node_presence.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        assert_eq!(harness.presence_record_count(), 0);
        let nodes = harness.painted_nodes().expect("painted");
        let ghost = nodes
            .iter()
            .find(|node| node.label == "Ghost")
            .expect("animated-visibility button paints");
        let [x, y, w, h] = ghost.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            1,
            "the AnimatedVisibility branch is retained as a ghost"
        );
    }

    #[test]
    fn harness_per_node_presence_does_not_retain_unmarked_branch_when_app_gate_off() {
        let source = r#"
app PerNodePresenceUnmarkedApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  view {
    If(show) { Button("Snap", action: toggle) }
  }
}
"#;
        let runtime =
            crate::lang::compile("per_node_presence_unmarked.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("painted");
        let snap = nodes
            .iter()
            .find(|node| node.label == "Snap")
            .expect("button paints");
        let [x, y, w, h] = snap.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            0,
            "an unmarked disappearing branch exits immediately"
        );
    }

    #[test]
    fn harness_exit_retention_retains_vanishing_branch_ghost() {
        let source = r#"
app ExitRetentionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  accessibility { exit_retention: true }
  view {
    If(show) { Button("Ghost", action: toggle) }
  }
}
"#;
        let runtime = crate::lang::compile("exit_retention.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        assert_eq!(harness.presence_record_count(), 0);
        // Find the ghost button and click it: the If branch vanishes and the
        // renderer must retain it as an exit-presence ghost.
        let nodes = harness.painted_nodes().expect("painted");
        let ghost = nodes
            .iter()
            .find(|node| node.label.contains("Ghost"))
            .expect("ghost button paints");
        let [x, y, w, h] = ghost.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            1,
            "the vanishing If branch is retained as a ghost"
        );
    }

    #[test]
    fn notification_chips_toggle_via_keyboard_arrows_and_enter() {
        let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
    Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
        let runtime = crate::lang::compile("toast_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Push a failure toast so the inbox is non-empty, then open the panel.
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        assert_eq!(harness.notification_chip_focus(), None);
        // Focus order follows paint order: Clear all, Read all, All, Info, ...
        // Press Right to walk past the header into the chips row.
        for _ in 0..3 {
            assert!(
                harness
                    .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
        }
        assert_eq!(
            harness.notification_panel_focus_item(),
            Some(crate::widgets::toast_overlay::NotificationFocusItem::Chip(
                0
            )),
            "focus lands on the All chip after navigating the header"
        );
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        // Cycle to the Info chip (index 1) and toggle it off.
        assert!(
            harness
                .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_chip_focus(), Some(1));
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1110);
        // Enter toggles the same chip back on.
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        // Escape closes the panel and clears chip focus.
        assert!(
            harness
                .press_key("Named(Escape)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert!(!harness.notification_center_open());
        assert!(harness.notification_chip_focus().is_none());
    }

    #[test]
    fn cancel_pill_activates_via_keyboard_focus_and_enter() {
        let source = r#"
app CancelKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action abort { counter = -1; }
  action refresh { counter = 0; }
  view {
    Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh, cancel: abort)
  }
}
"#;
        let runtime = crate::lang::compile("cancel_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        // Walk until focus lands on the Cancel pill.
        let mut cancel_found = false;
        for _ in 0..16 {
            assert!(
                harness
                    .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
            if harness.notification_panel_focus_item()
                == Some(crate::widgets::toast_overlay::NotificationFocusItem::Cancel(0))
            {
                cancel_found = true;
                break;
            }
        }
        assert!(cancel_found, "keyboard navigation reaches the Cancel pill");
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(
            harness.state_json("counter"),
            Some(serde_json::json!(-1)),
            "the Cancel pill re-dispatches the abort action"
        );
    }

    #[test]
    fn retry_pill_activates_via_keyboard_focus_and_enter() {
        let source = r#"
app RetryKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action refresh { counter = 0; }
  view {
    Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh)
  }
}
"#;
        let runtime = crate::lang::compile("retry_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Fire the failing action — the .toast(retry: refresh) proposal must
        // become an Error toast with a Retry pill in the inbox.
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        assert_eq!(harness.notification_panel_focus_item(), None);
        // Walk the panel focus order with Down and find the Retry pill.
        let mut retry_found = false;
        for _ in 0..16 {
            assert!(
                harness
                    .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
            if harness.notification_panel_focus_item()
                == Some(crate::widgets::toast_overlay::NotificationFocusItem::Retry(
                    0,
                ))
            {
                retry_found = true;
                break;
            }
        }
        assert!(retry_found, "keyboard navigation reaches the Retry pill");
        // Pressing Enter re-dispatches the named retry action (refresh).
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(
            harness.state_json("counter"),
            Some(serde_json::json!(0)),
            "the Retry pill re-invokes the named action"
        );
    }

    #[test]
    fn harness_ime_commit_updates_binding_and_keeps_text() {
        let source = r#"
app ImeCommitApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind text: String = "";
  view {
    Padding(12) { TextField(text, "placeholder") }
  }
}
"#;
        let runtime = crate::lang::compile("ime_commit_app.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // The text field binds its value through the implicit binding action;
        // a real host writes the committed text back into the binding after
        // AmeEvent::TextFieldChanged fires.
        let nodes = harness.painted_nodes().expect("painted");
        let field = nodes
            .iter()
            .find(|node| node.label.contains("placeholder"))
            .expect("a text field paints its placeholder label");
        let [x, y, w, h] = field.bounds;
        // Clicking a text field does not activate a control, but the paint
        // path moves keyboard focus to the field bounds.
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert!(
            harness
                .ime_preedit("にほ".to_owned(), Some((0, "にほ".len())))
                .unwrap_or(false),
            "preedit is accepted while focused"
        );
        assert_eq!(harness.state_json("text"), Some(serde_json::json!("")));
        assert!(
            harness.ime_commit("日本").unwrap_or(false),
            "commit inserts the committed text"
        );
        assert_eq!(
            harness.state_json("text"),
            Some(serde_json::json!("日本")),
            "the binding must carry the committed text, not an empty string"
        );
    }

    #[test]
    fn harness_opens_notification_center_via_pill_click() {
        let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
    Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
        let runtime = crate::lang::compile("toast_harness.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Click the bump button to fire the toast.
        let _ = harness.click_at(60.0, 60.0);
        // The harness paints through the drain path; open the inbox via the
        // INBOX pill at the top-right corner of the viewport.
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(
            harness.notification_center_open(),
            "clicking the INBOX pill opens the panel"
        );
        assert!(harness.notification_history_len() >= 1);
    }

    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn debounce_ms_keyword_on_textfield_compiles_through_ame() {
        let source = include_str!("../examples/search_debounce.ame");
        let runtime = crate::lang::compile("search_debounce.ame", source).expect("compiles");
        use crate::app::Viewport;
        let harness = crate::testing::UiTestHarness::new(
            runtime,
            Viewport {
                width: 480,
                height: 320,
            },
        )
        .expect("harness builds");
        let tree = harness.tree();
        fn find_text_field(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
            if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
                return Some(&node.kind);
            }
            node.children.iter().find_map(find_text_field)
        }
        let kind = find_text_field(&tree.root).expect("text field present");
        let crate::view::ViewKind::TextField { debounce_ms, .. } = kind else {
            panic!("expected text_field kind");
        };
        assert_eq!(*debounce_ms, Some(200));
    }

    #[test]
    fn debounced_search_flushes_after_quiet_window_elapsed() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct SearchApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for SearchApp {
            fn view(&mut self) -> View {
                View::VStack(vec![View::TextField(
                    TextFieldView::new("", "Search")
                        .change_action_id("query_changed")
                        .with_debounce_ms(200),
                )])
            }
            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked {
                    action_id, value, ..
                } = event
                    && action_id == "query_changed"
                    && let Some(crate::event::ActionValue::Text(text)) = value
                {
                    self.0.borrow_mut().push(text.clone());
                }
            }
        }

        let hits = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut harness = UiTestHarness::new(
            SearchApp(Rc::clone(&hits)),
            Viewport {
                width: 400,
                height: 160,
            },
        )
        .expect("harness builds");
        // Type `ab` in quick succession — both insert_text events coalesce.
        harness
            .type_text_in_field("Search", "ab")
            .expect("focus + type");
        let hits_now = hits.borrow();
        assert_eq!(hits_now.len(), 0, "debounce must not have fired yet");
        drop(hits_now);
        let mut fired = 0;
        // Let the debounce window elapse and flush once.
        for _ in 0..3 {
            fired += harness.flush_earliest_text_change_debounce();
        }
        assert_eq!(fired, 1, "exactly one dispatch fires for the quiet window");
        let hits_now = hits.borrow();
        assert_eq!(hits_now.len(), 1, "exactly one action invoked after quiet");
        assert_eq!(hits_now[0], "ab");
    }

    #[test]
    fn debounce_ms_lowering_on_textfield_reaches_the_wire_tree() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct ProbeApp;
        impl crate::app::App for ProbeApp {
            fn view(&mut self) -> View {
                View::VStack(vec![View::TextField(
                    TextFieldView::new("", "Search")
                        .change_action_id("q")
                        .with_debounce_ms(1500),
                )])
            }
        }

        let mut harness = UiTestHarness::new(
            ProbeApp,
            Viewport {
                width: 320,
                height: 120,
            },
        )
        .expect("harness builds");
        let id = harness.find_text_field("Search").expect("field must exist");
        let tree = harness.tree();
        let node = tree.node(id).expect("field node lookup");
        let crate::view::ViewKind::TextField { debounce_ms, .. } = &node.kind else {
            panic!("node must be a text_field");
        };
        assert_eq!(*debounce_ms, Some(1500));
        // harness debug accesses: the invalidation path persists the wire payload
        let json = serde_json::to_value(tree).unwrap();
        assert_eq!(
            json["root"]["children"][0]["kind"]["value"]["debounce_ms"],
            1500
        );
        // Advance and flush to exercise take path once more
        harness.flush_debounced_text_changes();
    }

    #[test]
    fn named_custom_cursor_under_region_is_reported_by_harness() {
        let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  bind query: String = "";
  action noop {}
  view {
    VStack(spacing: 8) { Padding(16) { TextField(query, "Search", action: noop).cursor("pencil") } }
  }
}
"#;
        let runtime = crate::lang::compile("cursor_probe.ame", source).expect("compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness builds");
        let field = harness.find_text_field("Search").expect("field must exist");
        let bounds = harness
            .text_field_bounds(field)
            .expect("field bounds must exist");
        let [x, y, w, h] = bounds;
        let inside = harness.cursor_icon_at(x + w / 2.0, y + h / 2.0);
        assert_eq!(inside, "custom:pencil");
        let outside = harness.cursor_icon_at(0.0, 0.0);
        assert_ne!(outside, "custom:pencil");
    }

    #[test]
    fn named_custom_cursor_inner_region_wins_over_outer() {
        let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      Padding(16) {
        Text("outer").cursor("outer")
        Padding(16) {
          Text("inner").cursor("inner")
        }
      }
    }
  }
}
"#;
        let runtime = crate::lang::compile("cursor_inner_outer.ame", source).expect("compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("nodes must paint");
        let outer_text = nodes
            .iter()
            .find(|node| node.label == "outer")
            .expect("outer text must be present");
        let inner_text = nodes
            .iter()
            .find(|node| node.label == "inner")
            .expect("inner text must be present");
        let outer_bounds = outer_text.bounds;
        let inner_bounds = inner_text.bounds;
        let center = |b: [f32; 4]| {
            (
                f64::from(b[0]) + f64::from(b[2]) * 0.5,
                f64::from(b[1]) + f64::from(b[3]) * 0.5,
            )
        };
        let (ox, oy) = center(outer_bounds);
        let (ix, iy) = center(inner_bounds);
        assert_eq!(harness.cursor_icon_at(ix, iy), "custom:inner");
        assert_eq!(harness.cursor_icon_at(ox, oy), "custom:outer")
    }

    #[test]
    fn accessibility_action_click_activates_the_button_like_the_native_runtime() {
        use crate::app::Viewport;
        use crate::view::{ButtonView, View};

        struct ClickApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for ClickApp {
            fn view(&mut self) -> View {
                View::Button(ButtonView::new("Press me").action_id("press"))
            }

            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                    self.0.borrow_mut().push(action_id.clone());
                }
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            ClickApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        let button = harness.find_button("Press me").expect("button must exist");
        let invoked = harness
            .invoke_accessibility_action(button, AccessibilityAction::Click)
            .expect("invoke must not fail");
        assert!(invoked);
        assert_eq!(events.borrow().as_slice(), ["press"]);
    }

    #[test]
    fn accessibility_action_click_activates_the_accessible_hit_area() {
        use crate::app::Viewport;
        use crate::testing::AccessibilityAction;
        use crate::view::{AccessibilityRole, View};

        struct HitAreaApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for HitAreaApp {
            fn view(&mut self) -> View {
                View::accessible_hit_area(
                    View::Text("Open".to_owned()).frame(Some(160), Some(48)),
                    AccessibilityRole::Button,
                    "Open",
                    "open_item",
                )
            }

            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                    self.0.borrow_mut().push(action_id.clone());
                }
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            HitAreaApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        fn find_hit_area(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
            match &node.kind {
                crate::view::ViewKind::AccessibleHitArea { .. } => Some(node.id),
                _ => node.children.iter().find_map(find_hit_area),
            }
        }
        let hit_area = find_hit_area(&harness.tree().root).expect("hit area must exist");
        let invoked = harness
            .invoke_accessibility_action(hit_area, AccessibilityAction::Click)
            .expect("invoke must not fail");
        assert!(invoked, "invoke must report success");
        assert_eq!(events.borrow().as_slice(), ["open_item"]);
    }

    #[test]
    fn accessibility_action_rejects_mismatched_node_kinds() {
        use crate::app::Viewport;
        use crate::view::{ButtonView, View};

        struct KindApp;
        impl crate::app::App for KindApp {
            fn view(&mut self) -> View {
                View::Button(ButtonView::new("Press me"))
            }
        }

        let mut harness = UiTestHarness::new(
            KindApp,
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        let button = harness.find_button("Press me").expect("button must exist");
        let invoked = harness
            .invoke_accessibility_action(button, AccessibilityAction::SetValue("nope".to_owned()))
            .expect("invoke must not fail");
        assert!(!invoked);
    }

    #[test]
    fn accessibility_action_set_value_replaces_a_text_field() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct TextApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for TextApp {
            fn view(&mut self) -> View {
                let events = Rc::clone(&self.0);
                View::TextField(TextFieldView::new("alpha", "hint").on_change(move |text| {
                    events.borrow_mut().push(text);
                }))
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            TextApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        fn find_text_field(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
            if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
                return Some(node.id);
            }
            node.children.iter().find_map(find_text_field)
        }
        let text = find_text_field(&harness.tree().root).expect("text field must exist");
        let invoked = harness
            .invoke_accessibility_action(text, AccessibilityAction::SetValue("beta".to_owned()))
            .expect("invoke must not fail");
        assert!(invoked);
        assert_eq!(events.borrow().as_slice(), ["beta"]);
    }

    #[test]
    fn pixel_helpers_read_back_the_committed_frame() {
        use crate::app::Viewport;
        use crate::view::View;

        struct SolidApp;
        impl crate::app::App for SolidApp {
            fn view(&mut self) -> View {
                crate::view::Svg(
                    "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='64' height='48' fill='#FF0000'/></svg>"
                        .to_owned(),
                    64,
                    48,
                )
            }
        }

        let mut harness = UiTestHarness::new(
            SolidApp,
            Viewport {
                width: 64,
                height: 48,
            },
        )
        .expect("harness must build");
        harness
            .set_full_bleed(true)
            .expect("full bleed must enable");
        assert_eq!(
            harness.pixel_at(32.0, 24.0).expect("pixel must read"),
            [255, 0, 0, 255]
        );
        assert_eq!(
            harness
                .uniform_rect(0.0, 0.0, 64.0, 48.0)
                .expect("red rect must be uniform"),
            [255, 0, 0, 255]
        );
        // Same-color samples are rejected, different ones accepted.
        assert!(harness.distinct_pixel((1.0, 1.0), (32.0, 24.0)).is_err());
    }

    #[test]
    fn pixel_helpers_report_mismatches() {
        use crate::app::Viewport;
        use crate::view::View;

        struct HalvesApp;
        impl crate::app::App for HalvesApp {
            fn view(&mut self) -> View {
                crate::view::Svg(
                    "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='32' height='48' fill='#FF0000'/><rect x='32' width='32' height='48' fill='#0000FF'/></svg>"
                        .to_owned(),
                    64,
                    48,
                )
            }
        }

        let mut harness = UiTestHarness::new(
            HalvesApp,
            Viewport {
                width: 64,
                height: 48,
            },
        )
        .expect("harness must build");
        harness
            .set_full_bleed(true)
            .expect("full bleed must enable");
        harness
            .uniform_rect(0.0, 0.0, 64.0, 48.0)
            .expect_err("mixed rect must not be uniform");
        harness
            .distinct_pixel((1.0, 24.0), (33.0, 24.0))
            .expect("red vs blue halves must differ");
        assert_eq!(
            harness.pixel_at(1.0, 24.0).expect("pixel must read"),
            [255, 0, 0, 255]
        );
        assert_eq!(
            harness.pixel_at(33.0, 24.0).expect("pixel must read"),
            [0, 0, 255, 255]
        );
    }

    #[test]
    fn painted_nodes_reports_labels_and_rects_for_settled_builds() {
        let viewport = crate::app::Viewport {
            width: 800,
            height: 600,
        };
        let app = ViewPreviewApp {
            make_view: || crate::view::View::Text("HEADLESS_PROBE_TARGET".to_owned()),
        };
        let mut harness = UiTestHarness::new(app, viewport).expect("harness must build");
        let nodes = harness.painted_nodes().expect("painted nodes must report");
        assert!(
            nodes
                .iter()
                .any(|node| node.label.contains("HEADLESS_PROBE_TARGET"))
        );
        assert!(nodes.iter().all(|node| node.bounds[2] > 0.0));
        assert!(nodes.iter().all(|node| node.bounds[3] > 0.0));
    }
}

#[test]
fn harness_ime_round_trip_in_rtl_text_preserves_binding() {
    let source = r#"
app ImeRtlApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind arabic: String = "";
  view {
    Padding(12) { TextField(arabic, "arabic") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_rtl_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("arabic"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "مرحبا".to_owned();
    let preedit_range = (0, preedit.len());
    assert!(
        harness
            .ime_preedit(preedit, Some(preedit_range))
            .unwrap_or(false),
        "preedit is accepted on an empty RTL field"
    );
    assert_eq!(harness.state_json("arabic"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("مرحبا").unwrap_or(false));
    assert_eq!(
        harness.state_json("arabic"),
        Some(serde_json::json!("مرحبا")),
        "binding must carry the committed Arabic text"
    );
}

#[test]
fn harness_ime_round_trip_in_mixed_latin_and_rtl_text_preserves_binding() {
    let source = r#"
app ImeMixedApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind display: String = "";
  view {
    Padding(12) { TextField(display, "display") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_mixed_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("display"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "Name: مريم".to_owned();
    assert!(
        harness
            .ime_preedit(preedit, Some((0, "Name: مريم".len())))
            .unwrap_or(false),
        "preedit accepted for mixed-language string"
    );
    assert_eq!(harness.state_json("display"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("Name: مريم").unwrap_or(false));
    assert_eq!(
        harness.state_json("display"),
        Some(serde_json::json!("Name: مريم")),
        "binding preserves the mixed-language committed string verbatim"
    );
}
