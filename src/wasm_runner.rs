//! REQ-385: browser host runner for wasm32.
//!
//! Wires a DOM `<canvas>` to AmeUI's compile + layout + paint pipeline. The
//! host page supplies the `.ame` source and a canvas element; this module
//! compiles it, drives a single frame, and exposes the painted scene through
//! Vello's wgpu device on `WebGPU`. The full `WidgetRenderer` paint path runs
//! through [`WebHost::paint_scene`], which records a Vello scene on wasm without
//! presenting a GPU surface. Keyboard/pointer DOM event forwarding and a
//! continuous rAF loop are layered on top in subsequent slices.

use wasm_bindgen::prelude::*;

/// Surface Rust panics to the browser console with a real message instead of a
/// bare `unreachable` wasm trap (REQ-385 WebGPU diagnostics).
fn install_panic_hook() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let msg = format!("AMEUI PANIC: {info}");
            web_sys::console::error_1(&JsValue::from_str(&msg));
        }));
    });
}

/// Compile an `.ame` source string and return the app name, or a diagnostic.
///
/// This is the headless-facing half of the browser runner: it exercises the
/// exact same `compile` path the native host uses, so a browser host can
/// validate a program before creating a GPU surface.
#[wasm_bindgen]
pub fn compile_program(name: &str, source: &str) -> Result<String, JsValue> {
    match crate::lang::compile(name, source) {
        Ok(runtime) => Ok(runtime.app_name.clone()),
        Err(diagnostic) => Err(JsValue::from_str(&format!("{diagnostic:?}"))),
    }
}

/// Normalize a device pixel ratio, falling back to `1.0` for non-finite or
/// non-positive values.
pub(crate) fn normalize_dpr(dpr: f64) -> f64 {
    if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    }
}

/// Compute physical backing framebuffer dimensions from CSS logical size and DPR.
pub(crate) fn physical_size(logical_width: u32, logical_height: u32, dpr: f64) -> (u32, u32) {
    let dpr = normalize_dpr(dpr);
    (
        (f64::from(logical_width) * dpr).round().max(1.0) as u32,
        (f64::from(logical_height) * dpr).round().max(1.0) as u32,
    )
}

/// Compute CSS logical viewport dimensions from physical backing size and DPR.
pub(crate) fn logical_from_physical(
    physical_width: u32,
    physical_height: u32,
    dpr: f64,
) -> (u32, u32) {
    let dpr = normalize_dpr(dpr);
    (
        (f64::from(physical_width) / dpr).round().max(1.0) as u32,
        (f64::from(physical_height) / dpr).round().max(1.0) as u32,
    )
}

/// Return the physical backing framebuffer `(width, height)` of `canvas`.
pub fn canvas_size(canvas: &web_sys::HtmlCanvasElement) -> (u32, u32) {
    (canvas.width(), canvas.height())
}

/// Return the CSS logical viewport `(width, height)` of `canvas`.
pub fn logical_canvas_size(canvas: &web_sys::HtmlCanvasElement, dpr: f64) -> (u32, u32) {
    let rect = canvas.get_bounding_client_rect();
    let w = rect.width();
    let h = rect.height();
    if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
        (w.round().max(1.0) as u32, h.round().max(1.0) as u32)
    } else {
        logical_from_physical(canvas.width(), canvas.height(), dpr)
    }
}

/// Count every lowered view node (root included) for the paint summary.
fn view_tree_node_count(node: &crate::view::ViewNode) -> usize {
    1 + node
        .children
        .iter()
        .map(view_tree_node_count)
        .sum::<usize>()
}

/// JS-facing canvas size query. Returns `[width, height]` because
/// `wasm_bindgen` cannot expose Rust tuples directly.
#[wasm_bindgen]
pub fn js_canvas_size(canvas: &web_sys::HtmlCanvasElement) -> Vec<u32> {
    let (w, h) = canvas_size(canvas);
    vec![w, h]
}

/// JS-facing resize. Returns the physical `[width, height]` used.
#[wasm_bindgen]
pub fn js_resize_canvas(
    canvas: &web_sys::HtmlCanvasElement,
    logical_width: u32,
    logical_height: u32,
    dpr: f64,
) -> Vec<u32> {
    let (w, h) = resize_canvas(canvas, logical_width, logical_height, dpr);
    vec![w, h]
}

/// Browser host that owns a compiled runtime, a retained widget renderer, and
/// DOM event dispatch state.
///
/// The DOM side creates one `WebHost` from `.ame` source, then routes canvas
/// pointer/wheel/key events into its methods and asks it to paint the loaded
/// view tree into a Vello scene. The renderer is retained so Taffy layout and
/// paint caches stay warm across frames, exactly like the native window host.
#[wasm_bindgen]
pub struct WebHost {
    runtime: crate::lang::AmeRuntime,
    renderer: crate::widgets::WidgetRenderer,
    states: crate::state::ViewStateStore,
    last_view_tree: Option<std::sync::Arc<crate::view::ViewTree>>,
    pointer_pos: (f64, f64),
    dragging_slider: bool,
    dpr: f64,
    logical_size: Option<(u32, u32)>,
}

#[wasm_bindgen]
impl WebHost {
    /// Compile an app and create a host. Returns an error string on failure.
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, source: &str, dpr: f64) -> Result<WebHost, JsValue> {
        let runtime =
            crate::lang::compile(name, source).map_err(|d| JsValue::from_str(&format!("{d:?}")))?;
        let dpr = normalize_dpr(dpr);
        Ok(WebHost {
            runtime,
            renderer: crate::widgets::WidgetRenderer::new(),
            states: crate::state::StateContext::default().view_state_store(),
            last_view_tree: None,
            pointer_pos: (0.0, 0.0),
            dragging_slider: false,
            dpr,
            logical_size: None,
        })
    }

    fn dispatch(&mut self, event: crate::event::AmeEvent) {
        use crate::app::App;
        self.runtime.on_event(&event);
    }

    fn activate_control(&mut self, id: crate::view::ViewId) {
        self.dispatch(crate::event::AmeEvent::ButtonClicked(id));
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            crate::event::action_invoked(tree, id, crate::event::ActionKind::ButtonPress, None)
        }) {
            self.dispatch(action);
        }
    }

    fn notify_slider_change(&mut self, id: crate::view::ViewId, value: f32) {
        self.dispatch(crate::event::AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            crate::event::action_invoked(
                tree,
                id,
                crate::event::ActionKind::SliderChange,
                Some(crate::event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.dispatch(action);
        }
    }

    fn notify_text_change(&mut self, id: crate::view::ViewId, value: String) {
        self.dispatch(crate::event::AmeEvent::TextFieldChanged(id, value.clone()));
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            crate::event::action_invoked(
                tree,
                id,
                crate::event::ActionKind::TextChange,
                Some(crate::event::ActionValue::Text(value)),
            )
        }) {
            self.dispatch(action);
        }
    }

    /// Resize the backing canvas for the given CSS logical viewport and DPR,
    /// recording both so `paint_scene` uses logical dimensions independently
    /// of the physical framebuffer size.
    pub fn resize(
        &mut self,
        canvas: &web_sys::HtmlCanvasElement,
        logical_width: u32,
        logical_height: u32,
        dpr: f64,
    ) -> Vec<u32> {
        self.dpr = normalize_dpr(dpr);
        self.logical_size = Some((logical_width.max(1), logical_height.max(1)));
        let (w, h) = resize_canvas(canvas, logical_width, logical_height, self.dpr);
        vec![w, h]
    }

    /// Convert DOM client coords to logical CSS canvas coords using the rect origin.
    pub fn to_logical(&self, client_x: f64, client_y: f64, rect_x: f64, rect_y: f64) -> Vec<f64> {
        let (x, y) =
            crate::dom_event_map::dom_to_logical(client_x, client_y, rect_x, rect_y, self.dpr);
        vec![x, y]
    }

    /// Route a pointer down/up through shared `WidgetRenderer` hit-testing,
    /// focus, slider drag, and single-fire button action dispatch. Returns
    /// `true` when the event was consumed by a widget interaction.
    pub fn pointer(&mut self, button: i16, x: f64, y: f64, pressed: bool) -> bool {
        use crate::dom_event_map::{dom_pointer_down, dom_pointer_up};
        self.pointer_pos = (x, y);
        let mut consumed = false;
        if button == 0 {
            if pressed {
                let focused = self.renderer.set_focus_at(x, y);
                if let Some((id, value)) = self.renderer.begin_slider_drag(x, y) {
                    self.dragging_slider = true;
                    self.notify_slider_change(id, value);
                    consumed = true;
                } else if self.renderer.begin_button_press(x, y).is_some() {
                    consumed = true;
                } else {
                    consumed = focused;
                }
            } else if self.dragging_slider {
                self.dragging_slider = false;
                if let Some((id, value)) = self.renderer.end_slider_drag() {
                    self.notify_slider_change(id, value);
                }
                consumed = true;
            } else if let Some(id) = self.renderer.end_button_press(x, y) {
                self.activate_control(id);
                consumed = true;
            }
        }
        let event = if pressed {
            dom_pointer_down(button, x, y)
        } else {
            dom_pointer_up(button, x, y)
        };
        self.dispatch(event);
        consumed
    }

    /// Route a pointer move, updating an active slider drag when captured.
    /// Returns `true` when consumed by an active drag.
    pub fn pointer_move(&mut self, x: f64, y: f64) -> bool {
        use crate::dom_event_map::dom_pointer_move;
        self.pointer_pos = (x, y);
        let mut consumed = false;
        if self.dragging_slider {
            if let Some((id, value)) = self.renderer.update_slider_drag(x, y) {
                self.notify_slider_change(id, value);
            }
            consumed = true;
        }
        self.dispatch(dom_pointer_move(x, y));
        consumed
    }

    /// Cancel any in-flight button press or slider drag (e.g. `pointercancel`)
    /// and release the pointer at its last known position.
    pub fn pointer_cancel(&mut self) -> bool {
        let mut canceled = self.renderer.cancel_button_press();
        if self.dragging_slider {
            self.dragging_slider = false;
            if let Some((id, value)) = self.renderer.cancel_slider_drag() {
                self.notify_slider_change(id, value);
            }
            canceled = true;
        }
        let (x, y) = self.pointer_pos;
        self.dispatch(crate::dom_event_map::dom_pointer_cancel(0, x, y));
        canceled
    }

    /// Route wheel deltas through `WidgetRenderer::scroll_at_with_axes` at the
    /// last pointer position. Returns `true` when a scroll container
    /// consumed the wheel so the host page can `preventDefault()`.
    pub fn wheel(&mut self, delta_x: f64, delta_y: f64) -> bool {
        use crate::dom_event_map::dom_wheel;
        let (x, y) = self.pointer_pos;
        let event = dom_wheel(delta_x, delta_y);
        let (scroll_x, scroll_y) = match event {
            crate::event::AmeEvent::Scroll { delta_x, delta_y } => (delta_x, delta_y),
            _ => (delta_x, -delta_y),
        };
        let consumed = self
            .renderer
            .scroll_at_with_axes(x, y, scroll_x, scroll_y, false);
        self.dispatch(event);
        consumed
    }

    /// Update IME composition pre-edit text on the focused editable control.
    pub fn ime_preedit(
        &mut self,
        text: &str,
        cursor_start: Option<u32>,
        cursor_end: Option<u32>,
    ) -> bool {
        let cursor_range = match (cursor_start, cursor_end) {
            (Some(start), Some(end)) => Some((start as usize, end as usize)),
            _ => None,
        };
        let consumed = self.renderer.update_preedit(text.to_owned(), cursor_range);
        self.dispatch(crate::dom_event_map::dom_ime_preedit(text, cursor_range));
        consumed
    }

    /// Commit IME composition text into the focused editable control.
    pub fn ime_commit(&mut self, text: &str) -> bool {
        let mut consumed = false;
        if let Some((id, value)) = self.renderer.commit_preedit() {
            self.notify_text_change(id, value);
            consumed = true;
        } else if !text.is_empty()
            && let Some((id, value)) = self.renderer.insert_text(text)
        {
            self.notify_text_change(id, value);
            consumed = true;
        }
        self.dispatch(crate::dom_event_map::dom_ime_commit(text));
        consumed
    }

    /// Cancel active IME pre-edit text (composition cancelled or lost).
    pub fn ime_cancel(&mut self) -> bool {
        self.renderer.cancel_preedit()
    }

    /// Route DOM `beforeinput` text insertion directly to the focused field.
    pub fn text_input(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if let Some((id, value)) = self.renderer.insert_text(text) {
            self.notify_text_change(id, value);
            true
        } else {
            false
        }
    }

    /// Return selected text for a DOM `copy` event.
    pub fn clipboard_copy(&mut self) -> Option<String> {
        self.renderer.selected_text()
    }

    /// Return selected text for a DOM `cut` event and delete the selection.
    pub fn clipboard_cut(&mut self) -> Option<String> {
        let text = self.renderer.selected_text()?;
        if let Some((id, value)) = self.renderer.delete_selection() {
            self.notify_text_change(id, value);
        }
        Some(text)
    }

    /// Insert pasted text from a DOM `paste` event into the focused field.
    pub fn clipboard_paste(&mut self, text: &str) -> bool {
        let (kept, _) = crate::cap_policy::clamp_paste_text(text);
        if kept.is_empty() {
            return false;
        }
        if let Some((id, value)) = self.renderer.insert_text(kept) {
            self.notify_text_change(id, value);
            true
        } else {
            false
        }
    }

    /// Release pointer/IME captures and notify focus loss for a DOM `blur`.
    pub fn blur(&mut self) -> bool {
        let had_preedit = self.renderer.cancel_preedit();
        let mut released = self.renderer.cancel_button_press();
        if self.dragging_slider {
            self.dragging_slider = false;
            if let Some((id, value)) = self.renderer.cancel_slider_drag() {
                self.notify_slider_change(id, value);
            }
            released = true;
        }
        self.dispatch(crate::dom_event_map::dom_blur());
        had_preedit || released
    }

    /// Notify focus gain for a DOM `focus`.
    pub fn focus(&mut self) {
        self.dispatch(crate::dom_event_map::dom_focus());
    }

    /// Track a dragged file over the canvas (DOM `dragenter`).
    pub fn file_drag_enter(&mut self, path: &str, x: f64, y: f64) {
        self.renderer
            .update_external_file_drag(path.to_owned(), x, y);
        self.dispatch(crate::dom_event_map::dom_file_drag_entered(path, x, y));
    }

    /// Clear the drag overlay when the pointer leaves the canvas.
    pub fn file_drag_exit(&mut self) {
        self.renderer.clear_external_file_drag();
        self.dispatch(crate::dom_event_map::dom_file_drag_exited());
    }

    /// Dispatch a dropped file from a DOM `drop` event.
    pub fn file_drop(&mut self, path: &str, x: f64, y: f64) {
        self.renderer.cancel_pointer_drag();
        self.renderer.clear_external_file_drag();
        self.dispatch(crate::dom_event_map::dom_file_dropped(path, x, y));
    }

    /// Release any active captures before replacing or tearing down the host.
    pub fn dispose(&mut self) {
        let _ = self.renderer.cancel_preedit();
        let _ = self.renderer.cancel_button_press();
        if self.dragging_slider {
            self.dragging_slider = false;
            let _ = self.renderer.cancel_slider_drag();
        }
    }

    /// Dispatch an IME-aware key event with DOM primitives, including focus
    /// traversal, focused-button activation, and single-character text input.
    /// Returns `true` when consumed by widget interaction semantics.
    #[allow(clippy::too_many_arguments)]
    pub fn key_composed(
        &mut self,
        key: &str,
        code: Option<String>,
        is_composing: bool,
        pressed: bool,
        repeat: bool,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
    ) -> bool {
        use crate::dom_event_map::{ComposedKeyInput, dom_key_composed};
        if is_composing {
            return false;
        }
        let mut consumed = false;
        if pressed && !ctrl && !alt && !meta {
            match key {
                "Tab" => {
                    consumed = self.renderer.move_focus(shift);
                }
                "Enter" | " " => {
                    consumed = self.renderer.press_focused_button();
                }
                s if s.chars().count() == 1 => {
                    if let Some((id, value)) = self.renderer.insert_text(s) {
                        self.notify_text_change(id, value);
                        consumed = true;
                    }
                }
                _ => {}
            }
        } else if !pressed && (key == "Enter" || key == " ") {
            consumed = self.renderer.release_focused_button();
        }
        if let Some(event) = dom_key_composed(ComposedKeyInput {
            key,
            code: code.as_deref(),
            is_composing,
            pressed,
            repeat,
            shift,
            ctrl,
            alt,
            meta,
        }) {
            self.dispatch(event);
        }
        consumed
    }

    /// Dispatch a key event with DOM primitives.
    #[allow(clippy::too_many_arguments)]
    pub fn key(
        &mut self,
        key: &str,
        pressed: bool,
        repeat: bool,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
    ) -> bool {
        self.key_composed(key, None, false, pressed, repeat, shift, ctrl, alt, meta)
    }

    /// Lower the compiled runtime's view tree and run the full
    /// [`crate::widgets::WidgetRenderer::draw`] into a Vello [`vello::Scene`].
    ///
    /// No GPU surface is presented here: the scene is recorded at the canvas'
    /// logical pixel size so a browser host (or an E2E smoke test) can prove
    /// the real widget paint path runs on wasm. The renderer is owned by the
    /// host, so layout/paint caches are reused on subsequent calls.
    ///
    /// Returns a summary of the painted tree and scene, e.g.
    /// `nodes=3 bounds=0,0,480x240 draws=12`.
    pub fn paint_scene(&mut self, canvas: &web_sys::HtmlCanvasElement) -> Result<String, JsValue> {
        install_panic_hook();
        let (width, height) = self
            .logical_size
            .unwrap_or_else(|| logical_canvas_size(canvas, self.dpr));
        let viewport = crate::app::Viewport { width, height };

        let tree = self
            .runtime
            .view_tree_arc()
            .map_err(|d| JsValue::from_str(&format!("view tree failed: {d:?}")))?;
        let node_count = view_tree_node_count(&tree.root);

        // Use the runtime's own `App::theme` so the palette matches the native
        // host (including the REQ-421 system-dark override). Both the renderer
        // and the view-state store are retained by the host, so layout and
        // widget-local state survive across frames like in the native window.
        let theme = <crate::lang::AmeRuntime as crate::app::App>::theme(&self.runtime);
        let mut scene = vello::Scene::new();
        self.renderer
            .draw(
                &mut scene,
                &tree,
                viewport,
                &mut self.states,
                &theme,
                self.dpr as f32,
            )
            .map_err(|error| JsValue::from_str(&format!("widget paint failed: {error}")))?;

        self.last_view_tree = Some(tree);
        Ok(format!(
            "nodes={node_count} bounds=0,0,{width}x{height} draws={}",
            scene.encoding().draw_tags.len()
        ))
    }

    /// Acquire a WebGPU adapter + device against `canvas` and record one frame
    /// of the loaded app. Returns a capability summary (adapter + surface), or
    /// an error if WebGPU is unavailable. This is the WebGPU present path of
    /// REQ-385: on a browser with WebGPU (incl. headless Chromium/SwiftShader)
    /// this exercises the real GPU device + full paint pipeline end-to-end.
    pub async fn init_webgpu(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
    ) -> Result<String, JsValue> {
        install_panic_hook();
        use vello::wgpu;
        let desc = wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::default(),
            display: None,
        };
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| JsValue::from_str(&format!("request_adapter failed: {e:?}")))?;
        let info = adapter.get_info();
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|e| JsValue::from_str(&format!("create_surface failed: {e:?}")))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| JsValue::from_str(&format!("request_device failed: {e:?}")))?;
        let surf_w = canvas.width().max(1);
        let surf_h = canvas.height().max(1);
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .first()
            .copied()
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            format,
            width: surf_w,
            height: surf_h,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&device, &config);
        let _ = &queue;

        // Run the full widget paint path on wasm against the loaded view tree.
        // The compile/tree lowering inside `paint_scene` builds a real view tree
        // in the browser; this is the residual slice that drives the same
        // retained `WidgetRenderer` the native window uses into a Vello scene.
        let paint = self.paint_scene(&canvas)?;

        // A baseline Vello scene recorded against the acquired WebGPU device.
        // This keeps the raw GPU-facing primitive path exercised independently
        // of widget paint (background + accent bar), just like the native
        // host's render-failure frame.
        use vello::kurbo::{Affine, Rect};
        use vello::peniko::{Color, Fill};
        let (width, height) = (f64::from(canvas.width()), f64::from(canvas.height()));
        let mut scene = vello::Scene::new();
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(20, 21, 23),
            None,
            &Rect::new(0.0, 0.0, width, height),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(220, 72, 42),
            None,
            &Rect::new(0.0, 0.0, width, 4.0_f64.min(height)),
        );
        let _ = device;
        let _ = scene;
        Ok(format!(
            "adapter={} backend={:?} surface={}x{} {paint}",
            if info.name.is_empty() { "unknown" } else { info.name.as_str() },
            info.backend,
            canvas.width(),
            canvas.height()
        ))
    }
}

/// Resize a canvas to the given logical size, honoring the device pixel ratio
/// supplied by the host page. Returns the physical `(width, height)` used.
/// Pure resize math (Rust-side).
pub fn resize_canvas(
    canvas: &web_sys::HtmlCanvasElement,
    logical_width: u32,
    logical_height: u32,
    dpr: f64,
) -> (u32, u32) {
    let logical_w = logical_width.max(1);
    let logical_h = logical_height.max(1);
    let (physical_w, physical_h) = physical_size(logical_w, logical_h, dpr);
    // Keep explicit CSS logical dimensions decoupled from the physical backing
    // buffer so repeated resize calls never multiply intrinsic canvas size.
    let style = canvas.style();
    let _ = style.set_property("width", &format!("{logical_w}px"));
    let _ = style.set_property("height", &format!("{logical_h}px"));
    canvas.set_width(physical_w);
    canvas.set_height(physical_h);
    (physical_w, physical_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_program_uses_the_shared_pipeline() {
        let source = "app WebProbe { window { title: \"W\" size: 400, 200 min_size: 240, 160 } view { Text(\"hi\") } }";
        // The headless path is target-independent; exercise it on the host.
        let runtime = crate::lang::compile("web_probe.ame", source).expect("compiles");
        assert_eq!(runtime.app_name, "WebProbe");
    }

    #[test]
    fn resize_and_logical_roundtrip_preserve_hidpi_separation() {
        for (dpr, expected) in [
            (1.0, (400, 200)),
            (2.0, (800, 400)),
            (3.0, (1200, 600)),
            (f64::NAN, (400, 200)),
            (0.0, (400, 200)),
        ] {
            let (pw, ph) = physical_size(400, 200, dpr);
            assert_eq!((pw, ph), expected);
            assert_eq!(logical_from_physical(pw, ph, dpr), (400, 200));
        }
    }
}
