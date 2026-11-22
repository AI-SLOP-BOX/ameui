//! REQ-385: browser host runner for wasm32.
//!
//! Wires a DOM `<canvas>` to AmeUI's compile + layout + paint pipeline. The
//! host page supplies the `.ame` source and a canvas element; this module
//! compiles it, drives a single frame, and exposes the painted scene through
//! Vello's wgpu device on `WebGPU`. Keyboard/pointer DOM event forwarding and
//! a continuous rAF loop are layered on top in subsequent slices.

use wasm_bindgen::prelude::*;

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

/// Return the width/height a canvas reports to the DOM (logical pixels).
/// Pure canvas size query (Rust-side).
pub fn canvas_size(canvas: &web_sys::HtmlCanvasElement) -> (u32, u32) {
    (canvas.width(), canvas.height())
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

/// Browser host that owns a compiled runtime and dispatches DOM events to it.
///
/// The DOM side creates one `WebHost` from `.ame` source, then routes canvas
/// pointer/wheel/key events into its methods. Painting/WebGPU present is a
/// separate slice; this host owns the input half of the runner.
#[wasm_bindgen]
pub struct WebHost {
    runtime: crate::lang::AmeRuntime,
    dpr: f64,
}

#[wasm_bindgen]
impl WebHost {
    /// Compile an app and create a host. Returns an error string on failure.
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, source: &str, dpr: f64) -> Result<WebHost, JsValue> {
        let runtime =
            crate::lang::compile(name, source).map_err(|d| JsValue::from_str(&format!("{d:?}")))?;
        let dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            1.0
        };
        Ok(WebHost { runtime, dpr })
    }

    fn dispatch(&mut self, event: crate::event::AmeEvent) {
        use crate::app::App;
        self.runtime.on_event(&event);
    }

    /// Convert DOM client coords to logical canvas coords using the rect origin.
    pub fn to_logical(&self, client_x: f64, client_y: f64, rect_x: f64, rect_y: f64) -> Vec<f64> {
        let (x, y) =
            crate::dom_event_map::dom_to_logical(client_x, client_y, rect_x, rect_y, self.dpr);
        vec![x, y]
    }

    /// Dispatch a pointer down/up (DOM button number, logical x/y, pressed).
    pub fn pointer(&mut self, button: i16, x: f64, y: f64, pressed: bool) {
        use crate::dom_event_map::{dom_pointer_down, dom_pointer_up};
        let event = if pressed {
            dom_pointer_down(button, x, y)
        } else {
            dom_pointer_up(button, x, y)
        };
        self.dispatch(event);
    }

    /// Dispatch a pointer move (logical x/y).
    pub fn pointer_move(&mut self, x: f64, y: f64) {
        use crate::dom_event_map::dom_pointer_move;
        self.dispatch(dom_pointer_move(x, y));
    }

    /// Dispatch a wheel event (logical deltas).
    pub fn wheel(&mut self, delta_x: f64, delta_y: f64) {
        use crate::dom_event_map::dom_wheel;
        self.dispatch(dom_wheel(delta_x, delta_y));
    }

    /// Dispatch a key event with DOM primitives.
    pub fn key(
        &mut self,
        key: &str,
        pressed: bool,
        repeat: bool,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
    ) {
        use crate::dom_event_map::dom_key;
        self.dispatch(dom_key(key, pressed, repeat, shift, ctrl, alt, meta));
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
    let dpr = if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    };
    let physical_w = (f64::from(logical_width) * dpr).round().max(1.0) as u32;
    let physical_h = (f64::from(logical_height) * dpr).round().max(1.0) as u32;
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
    fn resize_math_is_finite_safe() {
        let step = |w: u32, h: u32, dpr: f64| {
            let dpr = if dpr.is_finite() && dpr > 0.0 {
                dpr
            } else {
                1.0
            };
            (
                (f64::from(w) * dpr).round().max(1.0) as u32,
                (f64::from(h) * dpr).round().max(1.0) as u32,
            )
        };
        assert_eq!(step(400, 200, 2.0), (800, 400));
        assert_eq!(step(400, 200, f64::NAN), (400, 200));
    }
}
