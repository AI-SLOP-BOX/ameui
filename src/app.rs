//! Public entry point for building Ame UI applications.

use std::{cell::Cell, collections::HashMap, ops::Range, sync::Arc, time::Duration};

use crate::asset::AssetStore;
use crate::event::AmeEvent;
use crate::theme::Theme;
use crate::view::{View, ViewTree};

pub use crate::state::{State, StateContext, StateStoreError, ViewStateStore};

#[path = "app/window_manager.rs"]
pub(crate) mod window_manager;

pub use window_manager::{WindowCommand, WindowManager};

/// Thread-safe sender for messages delivered to an app on Ame's native event
/// loop. Use it when a background operation must return data to app state.
#[derive(Clone)]
pub struct AppEventSender {
    send: Arc<dyn Fn(String) -> bool + Send + Sync>,
}

impl AppEventSender {
    pub(crate) fn new(send: impl Fn(String) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
        }
    }

    /// Queues a message for `App::on_event`; returns false if the event loop
    /// has already stopped.
    pub fn send(&self, message: impl Into<String>) -> bool {
        (self.send)(message.into())
    }
}

impl std::fmt::Debug for AppEventSender {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AppEventSender { .. }")
    }
}

/// Android's NativeActivity handle required when starting the winit event loop.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

/// The current drawable area, in platform-independent logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// Logical-pixel geometry for a host-rendered canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub clip_x: f32,
    pub clip_y: f32,
    pub clip_width: f32,
    pub clip_height: f32,
    pub scale_factor: f32,
}

/// A GPU texture registered with one Vello renderer for Canvas use.
/// The source texture is copied GPU-to-GPU into that renderer's atlas when sampled.
#[derive(Debug)]
pub struct CanvasTexture {
    image: vello::peniko::ImageData,
}

impl CanvasTexture {
    /// Dimensions of the registered texture in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.image.width, self.image.height)
    }

    /// The Vello image resource to draw into the scene.
    pub fn image_data(&self) -> &vello::peniko::ImageData {
        &self.image
    }
}

/// GPU access available while an application records a Canvas slot.
/// Textures must be created from this context's device to share the renderer.
pub struct CanvasContext<'a> {
    device: &'a vello::wgpu::Device,
    queue: &'a vello::wgpu::Queue,
    engine: &'a mut crate::core::engine::Engine,
    texture_draws: Cell<usize>,
    texture_bytes_referenced: Cell<usize>,
}

impl<'a> CanvasContext<'a> {
    /// Build a canvas context for a custom renderer using its own Vello engine.
    pub fn new(
        device: &'a vello::wgpu::Device,
        queue: &'a vello::wgpu::Queue,
        engine: &'a mut crate::core::engine::Engine,
    ) -> Self {
        Self {
            device,
            queue,
            engine,
            texture_draws: Cell::new(0),
            texture_bytes_referenced: Cell::new(0),
        }
    }

    /// The same device used by Ame and Vello for this window.
    pub fn device(&self) -> &vello::wgpu::Device {
        self.device
    }

    /// The same queue used by Ame and Vello for this window.
    pub fn queue(&self) -> &vello::wgpu::Queue {
        self.queue
    }

    /// Register a rendered texture for use by this Vello renderer.
    pub fn register_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        self.engine
            .register_canvas_texture(texture)
            .map(|image| CanvasTexture { image })
    }

    /// Replace a registered image's backing texture and return its prior
    /// texture for reuse. The dimensions and format must stay the same.
    pub fn replace_texture(
        &mut self,
        handle: &CanvasTexture,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        self.engine.replace_canvas_texture(&handle.image, texture)
    }

    /// Creates a 2D texture configured specifically for offscreen rendering and Canvas composition.
    ///
    /// The texture format is `Rgba8Unorm` and usages include `COPY_SRC`, `RENDER_ATTACHMENT`,
    /// and `TEXTURE_BINDING` plus any additional requested usages.
    pub fn create_render_target(
        &self,
        width: u32,
        height: u32,
        label: Option<&str>,
        extra_usages: vello::wgpu::TextureUsages,
    ) -> vello::wgpu::Texture {
        let usage = vello::wgpu::TextureUsages::COPY_SRC
            | vello::wgpu::TextureUsages::RENDER_ATTACHMENT
            | vello::wgpu::TextureUsages::TEXTURE_BINDING
            | extra_usages;
        self.device.create_texture(&vello::wgpu::TextureDescriptor {
            label,
            size: vello::wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        })
    }

    /// Synchronizes a managed render target texture and its CanvasTexture handle across resizes.
    ///
    /// If the existing texture matches the requested `(width, height)`, this reuses it without reallocating.
    /// If the size changed (or if uninitialized), it reallocates with the correct flags, unregisters the old handle,
    /// and registers the new texture.
    pub fn sync_render_target<'b>(
        &mut self,
        target: &'b mut Option<(vello::wgpu::Texture, CanvasTexture)>,
        width: u32,
        height: u32,
        label: Option<&str>,
        extra_usages: vello::wgpu::TextureUsages,
    ) -> Result<(&'b vello::wgpu::Texture, &'b CanvasTexture), String> {
        let width = width.max(1);
        let height = height.max(1);
        let needs_recreate = match target.as_ref() {
            Some((texture, handle)) => {
                texture.width() != width
                    || texture.height() != height
                    || handle.size() != (width, height)
            }
            None => true,
        };

        if needs_recreate {
            if let Some((_, old_handle)) = target.take() {
                self.unregister_texture(old_handle);
            }
            let texture = self.create_render_target(width, height, label, extra_usages);
            let handle = self.register_texture(texture)?;
            let new_texture = self.create_render_target(width, height, label, extra_usages);
            // Replace the backing texture so we have a standalone Texture handle for rendering
            let prior_texture = self.replace_texture(&handle, new_texture)?;
            *target = Some((prior_texture, handle));
        }

        let (texture, handle) = target
            .as_ref()
            .ok_or_else(|| "render target failed to initialize".to_owned())?;
        Ok((texture, handle))
    }

    /// Unregister an image and release its current GPU texture.
    pub fn unregister_texture(&mut self, handle: CanvasTexture) {
        self.engine.unregister_canvas_texture(handle.image);
    }

    /// Draw a registered texture stretched to the logical canvas bounds.
    /// The renderer already clips this call to the slot and its ancestor clips.
    pub fn draw_texture(
        &self,
        scene: &mut vello::Scene,
        handle: &CanvasTexture,
        bounds: CanvasBounds,
    ) {
        let (pixel_width, pixel_height) = handle.size();
        if pixel_width == 0
            || pixel_height == 0
            || !bounds.x.is_finite()
            || !bounds.y.is_finite()
            || !bounds.width.is_finite()
            || !bounds.height.is_finite()
            || bounds.width <= 0.0
            || bounds.height <= 0.0
        {
            return;
        }
        self.texture_draws
            .set(self.texture_draws.get().saturating_add(1));
        self.texture_bytes_referenced.set(
            self.texture_bytes_referenced.get().saturating_add(
                (pixel_width as usize)
                    .saturating_mul(pixel_height as usize)
                    .saturating_mul(4),
            ),
        );
        let transform = vello::kurbo::Affine::translate((f64::from(bounds.x), f64::from(bounds.y)))
            * vello::kurbo::Affine::scale_non_uniform(
                f64::from(bounds.width) / f64::from(pixel_width),
                f64::from(bounds.height) / f64::from(pixel_height),
            );
        scene.draw_image(
            &vello::peniko::ImageBrush::new(handle.image.clone()),
            transform,
        );
    }

    pub(crate) fn texture_usage(&self) -> (usize, usize) {
        (
            self.texture_draws.get(),
            self.texture_bytes_referenced.get(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerPhase {
    Moved,
    Down,
    Up,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerKind {
    Mouse,
    Touch,
}

/// Pointer input delivered in logical coordinates relative to a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPointerEvent {
    pub phase: CanvasPointerPhase,
    pub kind: CanvasPointerKind,
    /// Present for native touch pointers; mouse input uses `None`.
    pub pointer_id: Option<u64>,
    pub x: f64,
    pub y: f64,
    pub button: Option<crate::event::PointerButton>,
    pub modifiers: crate::event::KeyModifiers,
    /// True while Space is held with the pointer over a canvas and no text
    /// editor owning keyboard input. Apps can use this for temporary pan tools.
    pub space_pressed: bool,
}

/// Timing and complexity data for a successfully presented frame.
///
/// The runtime reports this on every presented frame, so applications and
/// development tools can track throughput and identify whether tree building,
/// UI recording, or GPU submission is responsible for a slow frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameMetrics {
    pub frame_index: u64,
    pub frames_per_second: f64,
    pub frame_interval_ms: f64,
    pub tree_build_ms: f64,
    pub ui_record_ms: f64,
    /// CPU time spent in the host's `draw_canvas` callbacks.
    pub canvas_record_ms: f64,
    /// Number of frames reusing the previously built view tree.
    pub reused_view_tree: bool,
    /// Calls to `CanvasContext::draw_texture` in this frame.
    pub canvas_texture_draws: usize,
    /// Source texture bytes referenced by `draw_texture`; this is an estimate,
    /// not a measurement of Vello atlas traffic or GPU execution.
    pub canvas_texture_bytes_referenced: usize,
    /// CPU wall time for Vello rendering, queue submission, and presentation.
    /// This is not GPU execution time; timestamp-query profiling is not enabled.
    pub gpu_submit_ms: f64,
    pub node_count: usize,
    /// Cache occupancy tracked by Ame; excludes allocator and GPU driver memory.
    pub cache: CacheMetrics,
    pub slow_frame: bool,
}

/// Accounted CPU-side cache usage for one presented frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheMetrics {
    /// Text measurement and rasterized text-image cache bytes.
    pub text_bytes: usize,
    /// Decoded raster and rasterized SVG cache bytes.
    pub image_bytes: usize,
    /// Decoded app asset cache bytes.
    pub asset_bytes: usize,
    /// Number of entries across the accounted measurement, text, image, and asset caches.
    pub entries: usize,
    /// Retained Vello scene fragments.
    pub scene_entries: usize,
    /// Reusable cosmic-text buffers. Their contents are not byte-accounted.
    pub text_buffers: usize,
}

impl CacheMetrics {
    /// Sum of accounted cache payload bytes, excluding allocator and GPU memory.
    pub fn tracked_bytes(self) -> usize {
        self.text_bytes
            .saturating_add(self.image_bytes)
            .saturating_add(self.asset_bytes)
    }
}

/// Initial native window settings for an Ame application.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    /// Hide the platform window frame. The application must provide its own
    /// window controls and drag region when this is enabled.
    pub titlebar_hidden: bool,
    /// Request a transparent native window. Platform compositors may limit
    /// how transparency is presented.
    pub transparent: bool,
    /// Request that the window remain above normal windows. The OS may ignore it.
    pub always_on_top: bool,
}

/// One command in an operating-system menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenuItem {
    /// Stable identifier returned to [`App::on_native_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
}

impl NativeMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// A titled group of commands displayed in the native application menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenu {
    pub title: String,
    pub items: Vec<NativeMenuItem>,
}

impl NativeMenu {
    pub fn new(title: impl Into<String>, items: Vec<NativeMenuItem>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
}

/// One command shown in a system-tray context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    /// Stable identifier passed to [`App::on_tray_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
}

impl TrayMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Static system-tray configuration created when the native event loop starts.
/// Icon bytes are unpremultiplied RGBA pixels, row-major, with dimensions in
/// physical pixels. Tray menus are currently fixed for the lifetime of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTrayConfig {
    pub tooltip: String,
    pub icon_rgba: Vec<u8>,
    pub icon_width: u32,
    pub icon_height: u32,
    pub items: Vec<TrayMenuItem>,
}

impl SystemTrayConfig {
    pub fn new(
        tooltip: impl Into<String>,
        icon_rgba: Vec<u8>,
        icon_width: u32,
        icon_height: u32,
        items: Vec<TrayMenuItem>,
    ) -> Self {
        Self {
            tooltip: tooltip.into(),
            icon_rgba,
            icon_width,
            icon_height,
            items,
        }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Ame UI".to_owned(),
            width: 960.0,
            height: 640.0,
            min_width: 320.0,
            min_height: 240.0,
            titlebar_hidden: false,
            transparent: false,
            always_on_top: false,
        }
    }
}

/// Implement this trait to receive normalized events and draw each frame.
pub trait App {
    /// Called when Ame can deliver messages from background work to this app.
    fn on_event_loop_ready(&mut self, _sender: AppEventSender) {}

    /// Use the full viewport for app content instead of reserving Ame's
    /// standard desktop chrome insets. This is intended for custom-chrome and
    /// edge-to-edge window designs; native window decorations remain owned by
    /// the host window configuration.
    fn full_bleed_layout(&self) -> bool {
        false
    }

    /// Insets the drawable content away from native occlusions such as a
    /// display cutout, home indicator, or visible software keyboard. Values
    /// are logical pixels. Mobile hosts should update this as the OS changes
    /// the safe area or keyboard frame; desktop apps normally use zero.
    fn viewport_insets(&self) -> crate::view::EdgeInsets {
        crate::view::EdgeInsets::default()
    }

    /// Choose semantic colors for Ame's built-in widgets.
    fn theme(&self) -> Theme {
        Theme::default()
    }

    /// Primary font family used by Ame's built-in widgets.
    /// When `None`, the default system font for the current OS is used
    /// (e.g. "Hiragino Sans" on macOS, "Yu Gothic UI" on Windows, "Noto Sans CJK JP" on Linux).
    fn font_family(&self) -> Option<&str> {
        None
    }

    /// Font files owned by the app and registered before the first frame.
    /// Return the borrowed bytes from a [`crate::FontRegistry`] stored on the
    /// app; the renderer copies them into its font database during startup.
    fn font_data(&self) -> Vec<&[u8]> {
        Vec::new()
    }

    /// Script-aware font selection for text shaping. Ame apps can declare this
    /// profile in an imported `fonts.ame` file; native apps may build it directly.
    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        None
    }

    /// Choose the initial title and size of the native window.
    fn window_config(&self) -> WindowConfig {
        WindowConfig::default()
    }

    /// Return whether the current document has unsaved changes. The native
    /// title gains a trailing `*` while this is true; apps still own saving and
    /// close-confirmation policy.
    fn window_modified(&self) -> bool {
        false
    }

    /// Describe native menu-bar groups. Currently installed on macOS and
    /// Windows; Linux requires a GTK-backed host window and is reported as
    /// unsupported by this winit backend.
    fn native_menus(&self) -> Vec<NativeMenu> {
        Vec::new()
    }

    /// Handle a command selected from the native menu bar.
    fn on_native_menu_action(&mut self, _id: &str) {}

    /// Configure an optional desktop system-tray icon. The icon is built on
    /// the native event-loop thread and remains alive until the application
    /// exits. Linux availability depends on a StatusNotifier-compatible host.
    fn system_tray(&self) -> Option<SystemTrayConfig> {
        None
    }

    /// Keep the process alive and hide the main window when the user closes it,
    /// provided a system-tray icon was successfully configured.
    fn close_to_tray(&self) -> bool {
        false
    }

    /// Called when the tray icon is activated. The default runtime behavior
    /// also shows, focuses, and redraws the main window.
    fn on_tray_icon_activated(&mut self) {}

    /// Handle a command selected from the system-tray menu.
    fn on_tray_menu_action(&mut self, _id: &str) {}

    /// Return `true` after an app action requests a graceful event-loop exit.
    /// This is checked after every native input event, so a confirmation UI
    /// can veto a close request and later exit after the user chooses discard.
    fn exit_requested(&self) -> bool {
        false
    }

    /// Decide whether a native close request should immediately end the app.
    /// Return `false` to keep the window alive, for example while showing an
    /// unsaved-changes dialog. A later action can request exit via
    /// [`App::exit_requested`].
    fn on_close_requested(&mut self) -> bool {
        true
    }

    /// Tune scroll feel for this app. The default profile follows the current
    /// desktop OS; applications may adjust it without making the view tree
    /// platform-specific.
    fn scroll_physics(&self) -> crate::platform::ScrollPhysics {
        crate::platform::ScrollPhysics::current()
    }

    /// Maximum width for centered app content. Return `None` for workspaces
    /// such as editors that need to use the full native window width.
    fn content_max_width(&self) -> Option<f32> {
        Some(1240.0)
    }

    /// Opt into periodic frames while the app has animated host-rendered
    /// canvas content. Ame reuses the last UI tree for these frames, so this
    /// does not call `view()` or revalidate bindings. Return `None` when idle;
    /// intervals below 8 ms are clamped to protect the event loop.
    fn canvas_frame_interval(&self) -> Option<Duration> {
        None
    }

    /// Called for every supported normalized window or input event.
    fn on_event(&mut self, _event: &AmeEvent) {}

    /// Handle an app-wide key binding before widget keyboard navigation.
    /// The window layer calls this only for a fresh key press when no text
    /// editor owns focus and IME composition is inactive.
    fn on_shortcut(&mut self, _key: &str, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Whether printable key presses should be preserved as key events while
    /// no text editor is focused, so app-wide shortcuts can receive them.
    fn has_global_shortcuts(&self) -> bool {
        false
    }

    /// Preserve raw key presses for a temporary app-owned key capture, even if
    /// a text control still has focus. The capture must consume those keys.
    fn captures_keyboard_input(&self) -> bool {
        false
    }

    /// Handle an active managed internal drag that was released without
    /// hitting any drop target. Coordinates are physical desktop pixels. Apps
    /// can use this for actions such as detaching a dock tab into a new window.
    fn on_internal_drop_released_outside(
        &mut self,
        _payload: &str,
        _desktop_x: i32,
        _desktop_y: i32,
    ) {
    }

    /// Receives the app's background task manager once the native event loop
    /// is ready. Hosts can spawn scoped work here and connect results to
    /// bindings through [`crate::lang::AmeRuntime::bind_task_result`].
    fn on_task_manager_ready(&mut self, _tasks: crate::task::TaskManager) {}

    /// Observe timing for each successfully presented frame. This callback is
    /// intended for diagnostics; avoid changing UI state from it.
    fn on_frame_metrics(&mut self, _metrics: FrameMetrics) {}

    /// Draw a non-interactive diagnostics HUD over the app's rendered scene.
    fn show_frame_metrics_overlay(&self) -> bool {
        false
    }

    /// Draw layout bounds and hovered-node details for development previews.
    fn show_layout_inspector_overlay(&self) -> bool {
        false
    }

    /// Optional development error shown above the last valid preview frame.
    /// Production apps should leave this unset.
    fn development_error_overlay_message(&self) -> Option<&str> {
        None
    }

    /// Describe the current UI. The runtime rebuilds this tree when a frame is requested.
    fn view(&mut self) -> View {
        View::VStack(Vec::new())
    }

    /// Describe the current UI with access to persistent node-scoped state.
    fn view_with_state(&mut self, _state: &mut ViewStateStore) -> View {
        self.view()
    }

    /// Supplies a tree produced by another frontend, such as JSON or a future
    /// `.ui`/language binding. Returning `Some` bypasses Rust `View` lowering;
    /// named actions are still delivered through [`AmeEvent::ActionInvoked`].
    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        None
    }

    /// Fallible variant for frontends that can fail while producing their tree.
    /// The window runtime uses this method so a malformed update can be reported
    /// without unwinding through the native event loop.
    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        Ok(self.shared_view_tree())
    }

    /// Shared-tree variant for runtimes that retain an immutable tree between
    /// frames. Implementations can avoid rebuilding and cloning large trees
    /// when only a redraw was requested.
    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.try_shared_view_tree().map(|tree| tree.map(Arc::new))
    }

    /// Receives visible ranges requested by virtual lists in the last rendered
    /// tree. Language runtimes can use these ranges to lower only visible rows.
    fn set_virtual_list_ranges(&mut self, _ranges: &HashMap<String, Range<usize>>) {}

    /// Supplies app-resolved image asset bytes to the renderer. Missing assets
    /// are requested through `AmeEvent::AssetRequested` and can be added later.
    fn asset_store(&self) -> AssetStore {
        AssetStore::default()
    }

    /// Add custom vector content to the supplied scene.
    ///
    /// This escape hatch is temporary while built-in widgets are being connected
    /// to layout and rendering. `tree` is the declarative result of `view()`.
    fn draw(&mut self, _scene: &mut vello::Scene, _viewport: Viewport, _tree: &ViewTree) {}

    /// Draw with access to state retained by each node's structural identity.
    fn draw_with_state(
        &mut self,
        scene: &mut vello::Scene,
        viewport: Viewport,
        tree: &ViewTree,
        _state: &mut ViewStateStore,
    ) {
        self.draw(scene, viewport, tree);
    }

    /// Draws host-owned content at a `Canvas("id")` node in tree order.
    /// Ame clips the supplied scene to the visible slot bounds. The context can
    /// register same-device `Rgba8Unorm` textures for GPU-side composition in
    /// this Vello scene. Vello copies them into its image atlas; this avoids CPU
    /// readback but is not zero-copy.
    fn draw_canvas(
        &mut self,
        _canvas_id: &str,
        _scene: &mut vello::Scene,
        _bounds: CanvasBounds,
        _context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
    }

    /// Receive pointer input over a canvas. Coordinates are relative to its
    /// logical bounds. Returning `true` consumes the event; consuming Down
    /// captures subsequent move/up events until release or cancellation.
    fn on_canvas_pointer_event(&mut self, _canvas_id: &str, _event: CanvasPointerEvent) -> bool {
        false
    }
}

/// Start an Ame application using the native winit event loop.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run(app)
}

/// Start an Android application using the `AndroidApp` supplied to
/// `android_main`. Android hosts must pass this handle so winit can bind its
/// event loop to the NativeActivity lifecycle and native surface.
#[cfg(target_os = "android")]
pub fn run_android<A: App + 'static>(
    android_app: AndroidApp,
    app: A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_android(android_app, app)
}

/// Start an Android app whose state is initialized from Ame's event context.
#[cfg(target_os = "android")]
pub fn run_with_android<A: App + 'static>(
    android_app: AndroidApp,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with_android(android_app, app_factory)
}

/// Start an app factory with a state context connected to the event loop.
pub fn run_with<A: App + 'static>(
    app: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with(app)
}

/// Vector geometry and colors available to app implementations.
pub use vello::{kurbo, peniko};
