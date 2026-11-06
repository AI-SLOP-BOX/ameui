//! Headless helpers for exercising native Rust views without opening a window.
//!
//! This is an interaction-test foundation, not a replacement for platform
//! input tests: it currently lays out a view tree and routes synthetic button,
//! text, focus, and slider interactions through the same widget hit-testing
//! and action registry used by the window runtime. Pointer movement can also
//! drive hover visuals without opening a native window.

use std::time::{Duration, Instant};

use crate::{
    app::{App, Viewport},
    asset::AssetStore,
    state::{StateContext, ViewStateStore},
    view::{ActionRegistry, ViewBuildError, ViewId, ViewTree},
    widgets::WidgetRenderer,
};

/// A rendered, windowless view that can receive synthetic pointer presses.
pub struct UiTestHarness<A: App> {
    app: A,
    viewport: Viewport,
    renderer: WidgetRenderer,
    state_context: StateContext,
    state: ViewStateStore,
    tree: ViewTree,
    actions: ActionRegistry,
    animation_time: Instant,
}

impl<A: App> UiTestHarness<A> {
    /// Build and lay out an app at a logical viewport size without creating a
    /// native window or GPU surface.
    pub fn new(mut app: A, viewport: Viewport) -> Result<Self, UiTestError> {
        let animation_time = Instant::now();
        let state_context = StateContext::default();
        let mut state = state_context.view_state_store();
        let built = app
            .view_with_state(&mut state)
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
            renderer,
            state_context,
            state,
            tree: built.tree,
            actions: built.actions,
            animation_time,
        };
        harness.draw_current()?;
        Ok(harness)
    }

    /// Current built tree, useful for finding stable test targets.
    pub fn tree(&self) -> &ViewTree {
        &self.tree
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
        self.draw_current()?;
        Ok(was_animating || tooltip_appeared || self.renderer.has_active_animations())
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

    /// Move keyboard focus forward or backward in widget tree order.
    pub fn tab(&mut self, reverse: bool) -> bool {
        self.renderer.move_focus(reverse)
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
        let has_text_target = self.renderer.focused_text_field_id().is_some();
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
        if changed {
            self.draw_current()?;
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
        self.renderer.select_to_point(start_x, start_y);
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
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// Focus the editable control under a logical pointer position.
    pub fn focus_at(&mut self, x: f64, y: f64) -> bool {
        self.renderer.set_focus_at(x, y);
        self.renderer.has_text_focus()
    }

    /// Insert committed text into the focused field and dispatch the same
    /// change callbacks/events as the native runtime.
    pub fn type_text(&mut self, text: &str) -> Result<bool, UiTestError> {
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
                self.draw_current()?;
            }
            return Ok(changed);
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
        self.renderer.set_focus_at(x, y);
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

    /// Click the center of a button identified from the current tree.
    pub fn click_button(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        let Some([x, y, width, height]) = self.button_bounds(id) else {
            return Ok(false);
        };
        Ok(self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))? == Some(id))
    }

    /// Drag a slider from its center to a normalized horizontal position.
    /// Every value change is routed through the app callback and host event
    /// path, then the tree is rebuilt when the drag ends.
    pub fn drag_slider_to(&mut self, id: ViewId, fraction: f32) -> Result<bool, UiTestError> {
        let Some([x, y, width, height]) = self.renderer.slider_bounds(id) else {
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
        self.renderer.end_slider_drag();
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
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

    fn rebuild(&mut self) -> Result<(), UiTestError> {
        let built = self
            .app
            .view_with_state(&mut self.state)
            .build()
            .map_err(UiTestError::Build)?;
        self.tree = built.tree;
        self.actions = built.actions;
        self.draw_current()
    }

    fn draw_current(&mut self) -> Result<(), UiTestError> {
        let mut scene = vello::Scene::new();
        self.renderer
            .draw_with_assets(
                &mut scene,
                &self.tree,
                self.viewport,
                &mut self.state,
                &self.app.theme(),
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

    fn notify_text_change(&mut self, id: ViewId, value: String) {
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
    }
}

/// Failures encountered while building or laying out a headless test view.
#[derive(Debug)]
pub enum UiTestError {
    Build(ViewBuildError),
    Layout(String),
}

impl std::fmt::Display for UiTestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Build(error) => write!(formatter, "view build failed: {error}"),
            Self::Layout(error) => write!(formatter, "headless layout failed: {error}"),
        }
    }
}

impl std::error::Error for UiTestError {}
