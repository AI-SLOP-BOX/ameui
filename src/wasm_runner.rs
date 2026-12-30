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

/// Retained WebGPU state for the browser canvas: the surface, device, Vello
/// renderer, and the intermediate `Rgba8Unorm` target Vello computes into
/// before blitting to the swapchain. Keeping it on the host lets `resize`
/// reconfigure the surface and lets `paint_scene` present real frames.
struct WebGpuState {
    surface: vello::wgpu::Surface<'static>,
    device: vello::wgpu::Device,
    queue: vello::wgpu::Queue,
    config: vello::wgpu::SurfaceConfiguration,
    renderer: vello::Renderer,
    target_texture: vello::wgpu::Texture,
    target_view: vello::wgpu::TextureView,
    blitter: vello::wgpu::util::TextureBlitter,
}

fn create_render_target(
    device: &vello::wgpu::Device,
    width: u32,
    height: u32,
) -> (vello::wgpu::Texture, vello::wgpu::TextureView) {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui web render target"),
        size: vello::wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING
            | vello::wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    (texture, view)
}

impl WebGpuState {
    fn new(
        surface: vello::wgpu::Surface<'static>,
        device: vello::wgpu::Device,
        queue: vello::wgpu::Queue,
        config: vello::wgpu::SurfaceConfiguration,
        renderer: vello::Renderer,
        blitter: vello::wgpu::util::TextureBlitter,
        width: u32,
        height: u32,
    ) -> Self {
        let (target_texture, target_view) = create_render_target(&device, width, height);
        Self {
            surface,
            device,
            queue,
            config,
            renderer,
            target_texture,
            target_view,
            blitter,
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        let (texture, view) = create_render_target(&self.device, width, height);
        self.target_texture = texture;
        self.target_view = view;
    }

    fn present_scene(
        &mut self,
        scene: &vello::Scene,
        background: vello::peniko::Color,
    ) -> Result<bool, JsValue> {
        use vello::wgpu;
        let width = self.config.width;
        let height = self.config.height;
        if width == 0 || height == 0 {
            return Ok(false);
        }

        // Vello requires a non-empty resource patch table; mirror the native
        // engine's keepalive so solid-only scenes still rasterize.
        static KEEPALIVE: std::sync::OnceLock<vello::peniko::ImageData> =
            std::sync::OnceLock::new();
        let mut keepalive_scene;
        let active_scene = if scene.encoding().resources.patches.is_empty() {
            let image = KEEPALIVE.get_or_init(|| vello::peniko::ImageData {
                data: vello::peniko::Blob::new(std::sync::Arc::new([0u8; 4])),
                format: vello::peniko::ImageFormat::Rgba8,
                alpha_type: vello::peniko::ImageAlphaType::Alpha,
                width: 1,
                height: 1,
            });
            keepalive_scene = vello::Scene::new();
            keepalive_scene.append(scene, None);
            keepalive_scene.draw_image(image, vello::kurbo::Affine::translate((-16.0, -16.0)));
            &keepalive_scene
        } else {
            scene
        };

        self.renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                active_scene,
                &self.target_view,
                &vello::RenderParams {
                    base_color: background,
                    width,
                    height,
                    antialiasing_method: vello::AaConfig::Area,
                },
            )
            .map_err(|e| JsValue::from_str(&format!("vello render_to_texture failed: {e}")))?;

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    other => {
                        return Err(JsValue::from_str(&format!(
                            "surface unavailable after reconfigure: {other:?}"
                        )));
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err(JsValue::from_str("surface lost during present"));
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(JsValue::from_str("surface validation error during present"));
            }
        };

        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ame-ui web present blit"),
            });
        self.blitter
            .copy(&self.device, &mut encoder, &self.target_view, &frame_view);
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(true)
    }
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
            dpr,
            logical_size: None,
            gpu: None,
        })
    }

    /// Register a runtime-provided TTF/OTF font and invalidate text caches.
    pub fn register_font(&mut self, bytes: &[u8]) -> Result<usize, JsValue> {
        self.renderer
            .load_font_data(bytes)
            .map_err(|error| JsValue::from_str(&error))
    }

    fn dispatch(&mut self, event: crate::event::AmeEvent) {
        use crate::app::App;
        self.runtime.on_event(&event);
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
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
        }
        vec![w, h]
    }

    /// Convert DOM client coords to logical CSS canvas coords using the rect origin.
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

    /// Forward IME composition text from the browser.
    pub fn ime_preedit(&mut self, text: &str) {
        self.dispatch(crate::event::AmeEvent::ImePreedit {
            text: text.to_owned(),
            cursor_range: None,
        });
    }

    /// Forward a committed IME composition string.
    pub fn ime_commit(&mut self, text: &str) {
        self.dispatch(crate::event::AmeEvent::ImeCommit(text.to_owned()));
    }

    /// Cancel an active pointer gesture when the browser sends pointercancel.
    pub fn pointer_cancel(&mut self, button: i16, x: f64, y: f64) {
        self.dispatch(crate::dom_event_map::dom_pointer_up(button, x, y));
    }

    /// Notify the runtime that the canvas lost focus.
    pub fn blur(&mut self) {
        self.dispatch(crate::event::AmeEvent::Focused(false));
    }

    /// Dispatch an IME-aware key event with DOM primitives.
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
    ) {
        use crate::dom_event_map::{ComposedKeyInput, dom_key_composed};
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
    ) {
        use crate::dom_event_map::dom_key;
        self.dispatch(dom_key(key, pressed, repeat, shift, ctrl, alt, meta));
    }

    /// Lower the compiled runtime's view tree and run the full
    /// [`crate::widgets::WidgetRenderer::draw`] into a Vello [`vello::Scene`].
    ///
    /// Returns the recorded scene, the runtime background color, and a summary
    /// of the painted tree, e.g. `nodes=3 bounds=0,0,480x240 draws=12`.
    fn record_scene(
        &mut self,
        canvas: &web_sys::HtmlCanvasElement,
    ) -> Result<(vello::Scene, vello::peniko::Color, String), JsValue> {
        let (width, height) = self
            .logical_size
            .unwrap_or_else(|| logical_canvas_size(canvas, self.dpr));
        let viewport = crate::app::Viewport { width, height };

        let tree = self
            .runtime
            .view_tree()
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

        let summary = format!(
            "nodes={node_count} bounds=0,0,{width}x{height} draws={}",
            scene.encoding().draw_tags.len()
        );
        Ok((scene, theme.background, summary))
    }

    /// Record the loaded view tree into a Vello scene and, when WebGPU has been
    /// initialized, present it to the canvas. Returns the paint summary, e.g.
    /// `nodes=3 bounds=0,0,480x240 draws=12`.
    pub fn paint_scene(&mut self, canvas: &web_sys::HtmlCanvasElement) -> Result<String, JsValue> {
        install_panic_hook();
        let (scene, background, summary) = self.record_scene(canvas)?;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.present_scene(&scene, background)?;
        }
        Ok(summary)
    }

    /// Acquire a WebGPU adapter, device, surface, and Vello renderer against
    /// `canvas`, render the loaded app's widget scene, and present one frame.
    /// Returns a capability summary (adapter + surface + paint stats), or an
    /// error if WebGPU is unavailable. This is the WebGPU present path of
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
        let renderer = vello::Renderer::new(
            &device,
            vello::RendererOptions {
                use_cpu: false,
                antialiasing_support: [vello::AaConfig::Area].into_iter().collect(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )
        .map_err(|e| JsValue::from_str(&format!("vello renderer init failed: {e}")))?;
        let blitter = wgpu::util::TextureBlitter::new(&device, format);
        self.gpu = Some(WebGpuState::new(
            surface, device, queue, config, renderer, blitter, surf_w, surf_h,
        ));

        // Run the full widget paint path on wasm against the loaded view tree,
        // then rasterize it with Vello and present the swapchain frame.
        let (scene, background, paint) = self.record_scene(&canvas)?;
        let presented = match self.gpu.as_mut() {
            Some(gpu) => gpu.present_scene(&scene, background)?,
            None => false,
        };
        Ok(format!(
            "adapter={} backend={:?} surface={}x{} presented={} {paint}",
            if info.name.is_empty() { "unknown" } else { info.name.as_str() },
            info.backend,
            surf_w,
            surf_h,
            u8::from(presented)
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
