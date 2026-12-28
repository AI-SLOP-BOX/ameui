//! REQ-385: browser host runner for wasm32.
//!
//! Wires a DOM `<canvas>` to AmeUI's compile + layout + paint + WebGPU present
//! pipeline and routes DOM pointer, wheel, keyboard, and IME composition events
//! through the shared `WidgetRenderer` hit-testing/focus/action pipeline.

use wasm_bindgen::prelude::*;

/// Surface Rust panics to the browser console with a real message instead of a
/// bare `unreachable` wasm trap (REQ-385 WebGPU diagnostics).
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("AMEUI PANIC: {info}");
        web_sys::console::error_1(&JsValue::from_str(&msg));
    }));
}

/// Compile an `.ame` source string and return the app name, or a diagnostic.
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

/// JS-facing canvas size query. Returns `[width, height]`.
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

/// Create Vello's offscreen `Rgba8Unorm` storage target texture for `width x height`.
fn create_target_view(
    device: &vello::wgpu::Device,
    width: u32,
    height: u32,
) -> vello::wgpu::TextureView {
    use vello::wgpu;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ame-ui webgpu target"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Retained WebGPU surface, device, queue, Vello renderer, and blit state.
struct WebGpuState {
    adapter_name: String,
    backend: String,
    surface: vello::wgpu::Surface<'static>,
    surface_config: vello::wgpu::SurfaceConfiguration,
    device: vello::wgpu::Device,
    queue: vello::wgpu::Queue,
    renderer: vello::Renderer,
    target_view: vello::wgpu::TextureView,
    blitter: vello::wgpu::util::TextureBlitter,
    width: u32,
    height: u32,
}

impl WebGpuState {
    fn reconfigure(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return;
        }
        self.surface_config.width = w;
        self.surface_config.height = h;
        self.surface.configure(&self.device, &self.surface_config);
        self.target_view = create_target_view(&self.device, w, h);
        self.width = w;
        self.height = h;
    }
}

/// Format an honest status line describing the outcome of a frame render.
pub(crate) fn format_frame_status(
    adapter_name: &str,
    backend: &str,
    physical_width: u32,
    physical_height: u32,
    logical_width: u32,
    logical_height: u32,
    node_count: usize,
    draw_count: usize,
    presented: bool,
) -> String {
    format!(
        "adapter={adapter_name} backend={backend} surface={physical_width}x{physical_height} presented={presented} nodes={node_count} bounds=0,0,{logical_width}x{logical_height} draws={draw_count}"
    )
}

/// Browser host that owns a compiled runtime, a retained widget renderer,
/// optional retained WebGPU surface state, and shared DOM interaction state.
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
    gpu: Option<WebGpuState>,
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
            gpu: None,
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

    /// Resize the backing canvas and reconfigure any retained WebGPU surface.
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
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.reconfigure(w, h);
        }
        vec![w, h]
    }

    /// Whether a WebGPU surface/device/renderer is currently retained.
    pub fn has_webgpu_surface(&self) -> bool {
        self.gpu.is_some()
    }

    /// Explicitly drop the retained WebGPU surface, device, queue, and renderer.
    pub fn dispose_webgpu(&mut self) {
        self.gpu = None;
    }

    /// Cancel active pointer/IME capture and drop retained GPU resources.
    pub fn dispose(&mut self) {
        self.pointer_cancel();
        self.ime_cancel();
        self.gpu = None;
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

    /// Route a pointer move, updating active slider drags when captured.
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

    /// Cancel any in-flight button press or slider drag (e.g. `pointercancel`).
    pub fn pointer_cancel(&mut self) -> bool {
        let mut canceled = self.renderer.cancel_button_press();
        if self.dragging_slider {
            self.dragging_slider = false;
            if let Some((id, value)) = self.renderer.cancel_slider_drag() {
                self.notify_slider_change(id, value);
            }
            canceled = true;
        }
        canceled
    }

    /// Route wheel deltas through `WidgetRenderer::scroll_at_with_axes` at the
    /// last pointer position. Returns `true` when a scroll container consumed it.
    pub fn wheel(&mut self, delta_x: f64, delta_y: f64) -> bool {
        use crate::dom_event_map::dom_wheel;
        let (x, y) = self.pointer_pos;
        let consumed = self.renderer.scroll_at_with_axes(x, y, delta_x, delta_y);
        self.dispatch(dom_wheel(delta_x, delta_y));
        consumed
    }

    /// Update IME composition preedit text on the focused editable control.
    pub fn ime_preedit(
        &mut self,
        text: &str,
        cursor_start: Option<u32>,
        cursor_end: Option<u32>,
    ) -> bool {
        let cursor_range = match (cursor_start, cursor_end) {
            (Some(s), Some(e)) => Some((s as usize, e as usize)),
            _ => None,
        };
        let consumed = self.renderer.update_preedit(text.to_owned(), cursor_range);
        self.dispatch(crate::event::AmeEvent::ImePreedit {
            text: text.to_owned(),
            cursor_range,
        });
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
        self.dispatch(crate::event::AmeEvent::ImeCommit(text.to_owned()));
        consumed
    }

    /// Cancel active IME preedit text.
    pub fn ime_cancel(&mut self) -> bool {
        self.renderer.cancel_preedit()
    }

    /// Route DOM `beforeinput` / text insertion directly to the focused field.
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

    /// Dispatch an IME-aware key event, handling focus traversal (`Tab`),
    /// focused button activation (`Enter` / `Space`), and text input.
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

    fn paint_widget_scene(
        &mut self,
        canvas: &web_sys::HtmlCanvasElement,
    ) -> Result<(vello::Scene, usize, u32, u32, vello::peniko::Color), JsValue> {
        let (width, height) = self
            .logical_size
            .unwrap_or_else(|| logical_canvas_size(canvas, self.dpr));
        let viewport = crate::app::Viewport { width, height };
        let tree = self
            .runtime
            .view_tree()
            .map_err(|d| JsValue::from_str(&format!("view tree failed: {d:?}")))?;
        let node_count = view_tree_node_count(&tree.root);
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
        Ok((scene, node_count, width, height, theme.background))
    }

    /// Lower the compiled runtime's view tree and run the full
    /// [`crate::widgets::WidgetRenderer::draw`] into a Vello [`vello::Scene`].
    pub fn paint_scene(&mut self, canvas: &web_sys::HtmlCanvasElement) -> Result<String, JsValue> {
        install_panic_hook();
        let (scene, node_count, width, height, _bg) = self.paint_widget_scene(canvas)?;
        Ok(format!(
            "nodes={node_count} bounds=0,0,{width}x{height} draws={}",
            scene.encoding().draw_tags.len()
        ))
    }

    /// Render the current widget scene into the retained WebGPU surface and
    /// present it to the canvas.
    pub fn render_frame(&mut self, canvas: &web_sys::HtmlCanvasElement) -> Result<String, JsValue> {
        install_panic_hook();
        use vello::wgpu;

        if self.gpu.is_none() {
            return Err(JsValue::from_str(
                "WebGPU surface not initialized; call init_webgpu first",
            ));
        }
        let (physical_w, physical_h) = canvas_size(canvas);
        if physical_w == 0 || physical_h == 0 {
            return Err(JsValue::from_str("canvas has zero physical size"));
        }

        let (scene, node_count, logical_w, logical_h, background) =
            self.paint_widget_scene(canvas)?;
        let draw_count = scene.encoding().draw_tags.len();

        let gpu = self.gpu.as_mut().expect("checked gpu.is_some()");
        gpu.reconfigure(physical_w, physical_h);

        let render_result = gpu.renderer.render_to_texture(
            &gpu.device,
            &gpu.queue,
            &scene,
            &gpu.target_view,
            &vello::RenderParams {
                base_color: background,
                width: gpu.width,
                height: gpu.height,
                antialiasing_method: vello::AaConfig::Area,
            },
        );
        if let Err(err) = render_result {
            return Err(JsValue::from_str(&format!(
                "vello render_to_texture failed: {err}"
            )));
        }

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                gpu.surface.configure(&gpu.device, &gpu.surface_config);
                return Ok(format_frame_status(
                    &gpu.adapter_name,
                    &gpu.backend,
                    gpu.width,
                    gpu.height,
                    logical_w,
                    logical_h,
                    node_count,
                    draw_count,
                    false,
                ));
            }
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(format_frame_status(
                    &gpu.adapter_name,
                    &gpu.backend,
                    gpu.width,
                    gpu.height,
                    logical_w,
                    logical_h,
                    node_count,
                    draw_count,
                    false,
                ));
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.gpu = None;
                return Err(JsValue::from_str("WebGPU surface lost"));
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(JsValue::from_str("WebGPU surface validation error"));
            }
        };

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ame-ui webgpu surface blit"),
            });
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        gpu.blitter
            .copy(&gpu.device, &mut encoder, &gpu.target_view, &frame_view);
        gpu.queue.submit([encoder.finish()]);
        gpu.queue.present(frame);

        Ok(format_frame_status(
            &gpu.adapter_name,
            &gpu.backend,
            gpu.width,
            gpu.height,
            logical_w,
            logical_h,
            node_count,
            draw_count,
            true,
        ))
    }

    /// Acquire a WebGPU surface, adapter, device, queue, and Vello renderer for
    /// `canvas`, retain them on `self`, and present the first frame of the
    /// loaded app's real widget scene.
    pub async fn init_webgpu(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
    ) -> Result<String, JsValue> {
        install_panic_hook();
        use vello::wgpu;

        self.gpu = None;
        let desc = wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::default(),
            display: None,
        };
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|e| JsValue::from_str(&format!("create_surface failed: {e:?}")))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| JsValue::from_str(&format!("request_adapter failed: {e:?}")))?;
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| JsValue::from_str(&format!("request_device failed: {e:?}")))?;

        let (raw_w, raw_h) = canvas_size(&canvas);
        let width = raw_w.max(1);
        let height = raw_h.max(1);
        let surface_config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| JsValue::from_str("surface is not supported by adapter"))?;
        surface.configure(&device, &surface_config);

        let renderer = vello::Renderer::new(
            &device,
            vello::RendererOptions {
                use_cpu: false,
                antialiasing_support: vello::AaSupport::all(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )
        .map_err(|e| JsValue::from_str(&format!("vello Renderer::new failed: {e}")))?;
        let target_view = create_target_view(&device, width, height);
        let blitter = wgpu::util::TextureBlitter::new(&device, surface_config.format);

        self.gpu = Some(WebGpuState {
            adapter_name: info.name,
            backend: format!("{:?}", info.backend),
            surface,
            surface_config,
            device,
            queue,
            renderer,
            target_view,
            blitter,
            width,
            height,
        });

        self.render_frame(&canvas)
    }
}

/// Resize a canvas to the given logical size, honoring the device pixel ratio
/// supplied by the host page. Returns the physical `(width, height)` used.
pub fn resize_canvas(
    canvas: &web_sys::HtmlCanvasElement,
    logical_width: u32,
    logical_height: u32,
    dpr: f64,
) -> (u32, u32) {
    let logical_w = logical_width.max(1);
    let logical_h = logical_height.max(1);
    let (physical_w, physical_h) = physical_size(logical_w, logical_h, dpr);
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

    #[test]
    fn format_frame_status_reports_presented_flag_honestly() {
        let ok = format_frame_status(
            "SwiftShader",
            "BrowserWebGpu",
            800,
            400,
            400,
            200,
            3,
            12,
            true,
        );
        assert!(ok.contains("presented=true"));
        assert!(ok.contains("surface=800x400"));
        assert!(ok.contains("bounds=0,0,400x200"));
        let skipped = format_frame_status(
            "SwiftShader",
            "BrowserWebGpu",
            800,
            400,
            400,
            200,
            3,
            12,
            false,
        );
        assert!(skipped.contains("presented=false"));
    }
}
