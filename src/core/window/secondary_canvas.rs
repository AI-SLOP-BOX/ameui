use super::multi_window_host::SecondaryWindowState;
use super::*;
use crate::app::{
    CanvasAccessibilityItem, CanvasBounds, CanvasGestureEvent, CanvasGestureKind,
    CanvasPointerEvent, CanvasPointerKind, CanvasPointerPhase, CanvasScrollEvent,
};
use crate::theme::Theme;
use std::collections::HashMap;

#[path = "secondary_canvas_input.rs"]
mod input;
pub(crate) use input::{
    cursor_for_pointer, dispatch_ime, dispatch_key, handle_a11y_action, handle_secondary_arrow_key,
    handle_secondary_clipboard_shortcut, secondary_focus_scopes,
};

fn canvas_bounds_or_zero(widgets: &WidgetRenderer, canvas_id: &str) -> CanvasBounds {
    widgets.canvas_bounds(canvas_id).unwrap_or(CanvasBounds {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        clip_x: 0.0,
        clip_y: 0.0,
        clip_width: 0.0,
        clip_height: 0.0,
        scale_factor: 1.0,
    })
}

pub(crate) fn collect_a11y_items<A: App>(
    widgets: &WidgetRenderer,
    app: &A,
) -> HashMap<String, Vec<CanvasAccessibilityItem>> {
    let mut map = HashMap::new();
    for (canvas_id, _) in widgets.canvas_slots() {
        let items = app.canvas_accessibility_items(canvas_id);
        if !items.is_empty() {
            map.insert(canvas_id.clone(), items);
        }
    }
    map
}

pub(crate) struct SecondaryCanvasRenderCtx<'a, A: App> {
    pub(crate) context: &'a RenderContext,
    pub(crate) engine: &'a mut Engine,
    pub(crate) app: &'a mut A,
    pub(crate) view_state: &'a mut ViewStateStore,
    pub(crate) state_context: &'a StateContext,
    pub(crate) tree: &'a crate::view::ViewTree,
    pub(crate) viewport: Viewport,
    pub(crate) theme: &'a Theme,
    pub(crate) scale_factor: f64,
    pub(crate) assets: &'a crate::asset::AssetStore,
}

pub(crate) fn render_with_canvas<A: App>(
    state: &mut SecondaryWindowState,
    ctx: SecondaryCanvasRenderCtx<'_, A>,
    logical_scene: &mut Scene,
) -> Result<(), String> {
    let SecondaryCanvasRenderCtx {
        context,
        engine,
        app,
        view_state,
        state_context,
        tree,
        viewport,
        theme,
        scale_factor,
        assets,
    } = ctx;
    state.widgets.set_host_zoom_scale(app.zoom_scale());
    state.widgets.set_gpu_glyph_text(true);
    let device = &context.devices[state.surface.dev_id].device;
    let queue = &context.devices[state.surface.dev_id].queue;
    let font_data = app.font_data();
    let mut canvas_context = CanvasContext::new(device, queue, engine, theme, &font_data);
    let mut record_ms = 0.0;
    let mut dispatch = RuntimeCanvasDispatch {
        app,
        context: &mut canvas_context,
        viewport,
        tree,
        record_ms: &mut record_ms,
    };
    let result = state.widgets.draw_with_assets_and_canvas(
        logical_scene,
        tree,
        viewport,
        view_state,
        theme,
        scale_factor as f32,
        false,
        assets,
        state_context,
        &mut dispatch,
    );
    if result.is_ok() {
        super::canvas_a11y::draw_focused_canvas_item_ring_for(
            &state.widgets,
            app,
            logical_scene,
            theme,
        );
    }
    result
}

pub(crate) fn ime_active<A: App + ?Sized>(state: &SecondaryWindowState, app: &A) -> bool {
    let Some(canvas_id) = &state.canvas_pointer_focus else {
        return false;
    };
    if state.widgets.canvas_bounds(canvas_id).is_none() {
        return false;
    }
    app.canvas_ime_cursor_area(canvas_id).is_some()
}

pub(crate) fn ime_cursor_area<A: App + ?Sized>(
    state: &SecondaryWindowState,
    app: &A,
    scale: f64,
) -> Option<(f64, f64, f64, f64)> {
    let canvas_id = state.canvas_pointer_focus.as_ref()?;
    let bounds = state.widgets.canvas_bounds(canvas_id)?;
    let (x, y, w, h) = app.canvas_ime_cursor_area(canvas_id)?;
    Some((
        (f64::from(bounds.x) + x) * scale,
        (f64::from(bounds.y) + y) * scale,
        (w * scale).max(1.0),
        (h * scale).max(1.0),
    ))
}

pub(crate) fn release_focus(state: &mut SecondaryWindowState, app: &mut dyn App) {
    state.widgets.focused_canvas_item = None;
    if let Some(previous) = state.canvas_pointer_focus.take() {
        app.on_canvas_focus_changed(&previous, false);
    }
}

pub(crate) fn cancel_capture(state: &mut SecondaryWindowState, app: &mut dyn App) {
    let Some(capture) = state.canvas_pointer_capture.take() else {
        return;
    };
    let bounds = canvas_bounds_or_zero(&state.widgets, &capture.canvas_id);
    app.on_canvas_pointer_event_with_bounds(
        &capture.canvas_id,
        CanvasPointerEvent {
            phase: CanvasPointerPhase::Cancelled,
            kind: capture.kind,
            pointer_id: capture.pointer_id,
            x: capture.last_x,
            y: capture.last_y,
            button: None,
            modifiers: state.modifiers,
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count: 1,
            space_pressed: false,
            delta_x: 0.0,
            delta_y: 0.0,
            locked: false,
        },
        bounds,
    );
}

pub(crate) fn clear_hover(state: &mut SecondaryWindowState, app: &mut dyn App) {
    let Some(prev_id) = state.hovered_canvas.take() else {
        return;
    };
    let bounds = canvas_bounds_or_zero(&state.widgets, &prev_id);
    app.on_canvas_pointer_event_with_bounds(
        &prev_id,
        CanvasPointerEvent {
            phase: CanvasPointerPhase::Leave,
            kind: CanvasPointerKind::Mouse,
            pointer_id: None,
            x: 0.0,
            y: 0.0,
            button: None,
            modifiers: state.modifiers,
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count: 1,
            space_pressed: false,
            delta_x: 0.0,
            delta_y: 0.0,
            locked: false,
        },
        bounds,
    );
}

fn update_hover(state: &mut SecondaryWindowState, app: &mut dyn App, lx: f64, ly: f64) {
    let next_id = state.widgets.canvas_at(lx, ly).map(|(id, _)| id.to_owned());
    if state.hovered_canvas == next_id {
        return;
    }
    if let Some(prev_id) = state.hovered_canvas.take() {
        let bounds = canvas_bounds_or_zero(&state.widgets, &prev_id);
        let (local_x, local_y) = state.widgets.canvas_local_point(&prev_id, lx, ly);
        app.on_canvas_pointer_event_with_bounds(
            &prev_id,
            CanvasPointerEvent {
                phase: CanvasPointerPhase::Leave,
                kind: CanvasPointerKind::Mouse,
                pointer_id: None,
                x: local_x,
                y: local_y,
                button: None,
                modifiers: state.modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: false,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
            bounds,
        );
    }
    if let Some(id) = next_id {
        let bounds = canvas_bounds_or_zero(&state.widgets, &id);
        let (local_x, local_y) = state.widgets.canvas_local_point(&id, lx, ly);
        app.on_canvas_pointer_event_with_bounds(
            &id,
            CanvasPointerEvent {
                phase: CanvasPointerPhase::Enter,
                kind: CanvasPointerKind::Mouse,
                pointer_id: None,
                x: local_x,
                y: local_y,
                button: None,
                modifiers: state.modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: false,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
            bounds,
        );
        state.hovered_canvas = Some(id);
    }
}

fn track_click(state: &mut SecondaryWindowState, canvas_id: &str, x: f64, y: f64) -> u32 {
    let now = Instant::now();
    let count = state.last_canvas_click.as_ref().map_or(1, |prev| {
        let within_time = now.saturating_duration_since(prev.at) <= Duration::from_millis(500);
        let dx = x - prev.x;
        let dy = y - prev.y;
        if prev.canvas_id == canvas_id && within_time && (dx * dx + dy * dy <= 16.0) {
            prev.count.saturating_add(1)
        } else {
            1
        }
    });
    state.last_canvas_click = Some(CanvasClickState {
        canvas_id: canvas_id.to_owned(),
        at: now,
        x,
        y,
        count,
    });
    count
}

pub(crate) fn dispatch_pointer(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    phase: CanvasPointerPhase,
    lx: f64,
    ly: f64,
    button: Option<crate::event::PointerButton>,
) -> bool {
    if phase == CanvasPointerPhase::Moved {
        update_hover(state, app, lx, ly);
    }
    let capture = state.canvas_pointer_capture.clone();
    let target = if let Some(capture) = &capture {
        state
            .widgets
            .canvas_bounds(&capture.canvas_id)
            .map(|bounds| (capture.canvas_id.clone(), bounds))
    } else {
        state
            .widgets
            .canvas_at(lx, ly)
            .map(|(id, bounds)| (id.to_owned(), bounds))
    };
    let Some((canvas_id, bounds)) = target else {
        if capture.is_some() {
            cancel_capture(state, app);
            return true;
        }
        if phase == CanvasPointerPhase::Down {
            release_focus(state, app);
        }
        return false;
    };
    let (local_x, local_y) = state.widgets.canvas_local_point(&canvas_id, lx, ly);
    let click_count = if phase == CanvasPointerPhase::Down {
        track_click(state, &canvas_id, local_x, local_y)
    } else {
        1
    };
    let consumed = app.on_canvas_pointer_event_with_bounds(
        &canvas_id,
        CanvasPointerEvent {
            phase,
            kind: CanvasPointerKind::Mouse,
            pointer_id: None,
            x: local_x,
            y: local_y,
            button,
            modifiers: state.modifiers,
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count,
            space_pressed: false,
            delta_x: 0.0,
            delta_y: 0.0,
            locked: false,
        },
        bounds,
    );
    if !consumed
        && phase == CanvasPointerPhase::Up
        && button == Some(crate::event::PointerButton::Primary)
        && let Some(action_id) = crate::app::canvas_button_action_at(
            &app.canvas_accessibility_items(&canvas_id),
            local_x,
            local_y,
        )
    {
        app.on_event(&AmeEvent::ActionInvoked {
            target: crate::view::ViewId(0),
            action_id,
            value: None,
        });
    }
    if phase == CanvasPointerPhase::Down {
        if consumed {
            if state.canvas_pointer_focus.as_deref() != Some(canvas_id.as_str()) {
                if let Some(previous) = state.canvas_pointer_focus.take() {
                    app.on_canvas_focus_changed(&previous, false);
                }
                state.canvas_pointer_focus = Some(canvas_id.clone());
                app.on_canvas_focus_changed(&canvas_id, true);
            }
            state.canvas_pointer_capture = Some(CanvasPointerCapture {
                canvas_id: canvas_id.clone(),
                pointer_id: None,
                kind: CanvasPointerKind::Mouse,
                last_x: local_x,
                last_y: local_y,
                raw_delta_x: 0.0,
                raw_delta_y: 0.0,
            });
        } else {
            release_focus(state, app);
        }
    } else if capture.is_some() {
        if let Some(active) = state.canvas_pointer_capture.as_mut() {
            active.last_x = local_x;
            active.last_y = local_y;
        }
        if matches!(
            phase,
            CanvasPointerPhase::Up | CanvasPointerPhase::Cancelled
        ) {
            state.canvas_pointer_capture = None;
        }
    }
    let captured = capture.is_some() || (phase == CanvasPointerPhase::Down && consumed);
    if consumed || captured {
        state.window.request_redraw();
    }
    consumed || captured
}

pub(crate) fn dispatch_scroll(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    lx: f64,
    ly: f64,
    delta_x: f64,
    delta_y: f64,
) -> bool {
    let Some((canvas_id, bounds)) = state
        .widgets
        .canvas_at(lx, ly)
        .map(|(id, b)| (id.to_owned(), b))
    else {
        return false;
    };
    let (local_x, local_y) = state.widgets.canvas_local_point(&canvas_id, lx, ly);
    let scroll = CanvasScrollEvent {
        x: local_x,
        y: local_y,
        delta_x,
        delta_y,
        modifiers: state.modifiers,
    };
    let consumed = app.on_canvas_scroll_with_bounds(&canvas_id, scroll, bounds);
    if consumed {
        state.window.request_redraw();
    }
    consumed
}

pub(crate) fn dispatch_gesture(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    event: &AmeEvent,
) -> bool {
    let gesture = match event {
        AmeEvent::Pinch { delta, phase } => CanvasGestureKind::Pinch {
            delta: *delta,
            phase: *phase,
        },
        AmeEvent::Pan {
            delta_x,
            delta_y,
            phase,
        } => CanvasGestureKind::Pan {
            delta_x: *delta_x,
            delta_y: *delta_y,
            phase: *phase,
        },
        AmeEvent::Rotate {
            delta_degrees,
            phase,
        } => CanvasGestureKind::Rotate {
            delta_degrees: *delta_degrees,
            phase: *phase,
        },
        _ => return false,
    };
    let Some((px, py)) = state.pointer_position else {
        return false;
    };
    let scale = valid_scale_factor(state.window.scale_factor());
    let (lx, ly) = (px / scale, py / scale);
    let Some((canvas_id, _)) = state
        .widgets
        .canvas_at(lx, ly)
        .map(|(id, b)| (id.to_owned(), b))
    else {
        return false;
    };
    let (local_x, local_y) = state.widgets.canvas_local_point(&canvas_id, lx, ly);
    let consumed = app.on_canvas_gesture(
        &canvas_id,
        CanvasGestureEvent {
            x: local_x,
            y: local_y,
            gesture,
            modifiers: state.modifiers,
        },
    );
    if consumed {
        state.window.request_redraw();
    }
    consumed
}
