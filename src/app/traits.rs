use super::*;
use crate::deep_link::DeepLink;

#[path = "canvas/dispatch.rs"]
mod canvas_dispatch;
pub use canvas_dispatch::{
    CanvasSlotDispatch, ClosureCanvasDispatch, TextEditUndoAction, TextEditUndoRecord,
};

/// Host-reported undo/redo history totals for the headless probe channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoHistoryState {
    pub undo_len: usize,
    pub redo_len: usize,
    pub last_undo_label: Option<String>,
    pub last_redo_label: Option<String>,
}

pub trait App {
    /// Receives the current logical-pixel bounds for an embedded native view
    /// slot (`NativeSurface("id")` in `.ame` or `View::native_surface`).
    /// Hosts position their platform view (WebView / GeckoView) here while
    /// AmeUI chrome paints above it.
    fn on_native_surface_layout(&mut self, _surface_id: &str, _bounds: NativeSurfaceBounds) {}

    /// Called when a previously published `NativeSurface` id is no longer
    /// present in the current view tree.
    fn on_native_surface_removed(&mut self, _surface_id: &str) {}

    /// Called when Ame can deliver messages from background work to this app.
    fn on_event_loop_ready(&mut self, _sender: AppEventSender) {}

    /// Receives the shared wgpu device and queue once Ame's GPU is ready.
    ///
    /// These are clones of the exact `Arc`s Ame and Vello render with, so an
    /// app may send them to background worker threads for async compute, video
    /// decode, or offscreen composition on the same GPU — no `map_read`
    /// round-trip through CPU memory. Each `Arc` is thread-safe (`Send + Sync`)
    /// and remains valid for the lifetime of the render device.
    ///
    /// Ame calls this exactly once, right after the native surface and the
    /// Vello engine are initialized. The default is a no-op, so existing apps
    /// are unaffected.
    fn on_gpu_ready(&mut self, _device: Arc<vello::wgpu::Device>, _queue: Arc<vello::wgpu::Queue>) {
    }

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

    /// Receives the logical window size before building the next view tree.
    fn set_layout_viewport(&mut self, _viewport: Viewport) {}

    /// Title shown in the native window chrome. Headless harnesses echo it
    /// through `amec measure --assert-window-title`; windowless backends report `None`.
    fn window_title(&self) -> Option<String> {
        None
    }

    /// Serialize one named host-owned binding to JSON. Default `None` for
    /// backends without host state; `AmeRuntime` reports declared bindings.
    fn state_json(&self, _name: &str) -> Option<serde_json::Value> {
        None
    }

    /// Current on-screen position of the gesture target (selected layer, drag
    /// handle, scrub marker, ...) in logical pixels. Hosts that can report it
    /// let `amec measure --app-bin --assert-no-jump` gate rendered-target
    /// tracking instead of pointer interpolation. Defaults to `None`.
    fn gesture_target_position(&self) -> Option<[f64; 2]> {
        None
    }

    /// Expose host undo/redo history totals and last action labels to the
    /// headless probe (`--assert-undo-coalesced`/`--assert-undo-label`).
    /// Defaults to `None`, which the probe reports as unsupported.
    fn undo_history_state(&self) -> Option<UndoHistoryState> {
        None
    }

    /// Choose semantic colors for Ame's built-in widgets.
    fn theme(&self) -> Theme {
        Theme::default()
    }

    /// Shared reusable design tokens resolved onto [`App::theme`] before paint.
    ///
    /// Returning a shared handle lets the host mutate tokens at runtime; the
    /// next frame resolves them over the base theme and repaints affected
    /// widgets. Defaults to `None` so existing apps are unaffected.
    fn design_token_set(
        &self,
    ) -> Option<std::rc::Rc<std::cell::RefCell<crate::design_tokens::TokenSet>>> {
        None
    }

    /// Catalog locales this app can actually serve, in host priority order.
    /// Defaults to an empty list so apps without translations are unaffected.
    /// Hosts normally derive this from the locales of their catalog set.
    fn available_locales(&self) -> Vec<Locale> {
        Vec::new()
    }

    /// Locale used when no host preference matches [`Self::available_locales`].
    /// `"en"` by default; `.ame` apps use their declared translations fallback.
    fn default_locale(&self) -> Locale {
        Locale::parse("en").expect("static default locale tag parses")
    }

    /// The locale negotiated from the host's declared preference against
    /// [`Self::available_locales`].
    ///
    /// Returns `None` when the host declared no locale in
    /// [`crate::app::WindowConfig::locale`], so existing apps see no change.
    /// When a preference exists this is the exact catalog the app/runtime has
    /// selected, and `on_event`/host code can read it for locale-dependent
    /// decisions. AmeRuntime additionally writes the resolved catalog key into
    /// the declared `translations(locale: ...)` binding, so text substitution
    /// uses the same locale.
    fn resolved_locale(&self) -> Option<Locale> {
        let config = self.window_config();
        crate::app::negotiate_locale(
            config.locale.as_deref(),
            &self.available_locales(),
            self.default_locale(),
        )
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

    /// Current declarative zoom scale consulted by `ZoomLod` branches.
    ///
    /// Hosts driving an infinite canvas or node graph override this to report
    /// their live zoom factor (mirroring a Float binding declared through
    /// `window { zoom: "binding" }`). The native draw path pushes this value
    /// into the renderer each frame via
    /// [`crate::widgets::WidgetRenderer::set_host_zoom_scale`]. Defaults to
    /// `1.0` so every existing app keeps the same LOD behaviour.
    fn zoom_scale(&self) -> f32 {
        1.0
    }

    /// Describe native menu-bar groups. Currently installed on macOS and
    /// Windows; Linux requires a GTK-backed host window and is reported as
    /// unsupported by this winit backend.
    fn native_menus(&self) -> Vec<NativeMenu> {
        Vec::new()
    }

    /// Handle a command selected from the native menu bar.
    fn on_native_menu_action(&mut self, _id: &str) {}

    /// Custom cursor images to create before the first window paints. Hosts
    /// supply RGBA pixel data directly — no filesystem or platform image
    /// dependency. Names referenced here (`window { cursor: "name" }` in
    /// `.ame`) are resolved at window creation; undeclared references are
    /// logged and ignored.
    fn custom_cursors(&self) -> Vec<crate::app::CustomCursorSpec> {
        Vec::new()
    }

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

    /// Decide whether a system/hardware back request (e.g. Android back
    /// gesture) should exit the app. Return `false` (default) when the app
    /// handles/swallows back navigation (for example popping a route in
    /// `on_event(&AmeEvent::BackRequested)`).
    fn on_back_requested(&mut self) -> bool {
        false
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

    /// Periodic tick interval delivered on the UI event loop via [`AmeEvent::Tick`]
    /// and [`App::on_tick`] (#104). Suppressed while occluded/suspended.
    fn tick_interval(&self) -> Option<Duration> {
        None
    }

    /// Called on each periodic tick when [`App::tick_interval`] is `Some(...)` (#104).
    fn on_tick(&mut self) {}

    /// Called when the native window becomes mapped/viewable (#106).
    fn on_window_mapped(&mut self) {}

    /// Called when a `Canvas` draw or texture update fails (#105).
    fn on_canvas_draw_error(&mut self, _canvas_id: &str, _error: &str) {}

    /// Called when a `NativeFileDialog::*_ui` completes on the event loop (#110).
    fn on_dialog_result(&mut self, _id: &str, _outcome: &crate::platform::DialogOutcome) {}

    /// Called when a window's DPI / scale factor changes (#128).
    /// `window_key` is `None` for the primary window and `Some(key)` for secondary windows.
    fn on_scale_factor_changed(&mut self, _window_key: Option<&str>, _scale_factor: f64) -> bool {
        false
    }

    /// Called for every supported normalized window or input event.
    fn on_event(&mut self, _event: &AmeEvent) {}

    /// If true, the first editable text field is focused whenever the window
    /// gains focus, which engages the OS IME for search-style surfaces.
    /// The default is false so pointer-driven apps keep click-to-focus.
    fn autofocus_first_field(&self) -> bool {
        false
    }

    /// Called when an OS-level `ame://...` deep link is opened for this app.
    /// Ame parses and validates the URL first, then delivers the same payload
    /// through [`AmeEvent::DeepLink`] via [`App::on_event`] and this callback.
    /// The default is a no-op so existing apps are unaffected.
    ///
    /// Installing the OS URL handler / single-instance listener is the host's
    /// responsibility; forward raw URLs from that callback on any thread with
    /// [`crate::app::AppEventSender::send_deep_link`].
    fn on_deep_link(&mut self, _link: DeepLink) {}

    /// Handle an app-wide key binding before widget keyboard navigation.
    /// The window layer calls this only for a fresh key press when no text
    /// editor owns focus and IME composition is inactive.
    fn on_shortcut(&mut self, _key: &str, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Handle an app-wide key release for momentary tools (e.g. Space-pan, Alt-snap) (#117).
    fn on_shortcut_release(&mut self, _key: &str, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Handle an app-wide key repeat event (#117).
    fn on_shortcut_repeat(&mut self, _key: &str, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Handle modifier-only changes (`Shift`/`Alt`/`Ctrl`/`Cmd`) even before pointer move (#117).
    fn on_modifiers_changed(&mut self, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Called when an OS-global hotkey chord is pressed (macOS, Windows, and
    /// Linux/X11 via `native_hotkey::NativeHotkeyMonitor`). `chord_id` is the
    /// stable id derived from the key code and modifiers; the built-in
    /// Option+Space preset's id is exposed as `DEFAULT_HOTKEY_CHORD_ID` and the
    /// Linux/Windows Ctrl+Space preset's id as `LINUX_HOTKEY_CHORD_ID`. The
    /// default is a no-op so hosts opt in explicitly.
    fn on_global_hotkey(&mut self, _chord_id: u32) {}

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

    /// Drain pending host-owned toast proposals. Default: nothing to drain;
    /// hosts that use the notification outbox override this (AmeRuntime does).
    fn drain_toasts(&mut self) -> Vec<crate::notification::ToastEntry> {
        Vec::new()
    }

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

    /// Accessibility adaptation declared by the app, honoured by the renderer.
    /// Hosts report system-level High Contrast / Reduce Motion preferences
    /// through their own platform hooks; the `.ame` runtime reads its
    /// `accessibility { reduced_motion ... }` block.
    fn accessibility_adaptation(&self) -> crate::lang::AccessibilityAdaptation {
        // Defaults keep the desktop focus ring visible — opt-out lives in
        // `theme(focus_ring = ...)` overrides or `accessibility { focus_ring: false }`.
        crate::lang::AccessibilityAdaptation::default()
    }

    /// Opt-in layout-move interpolation. Defaults to false; override to enable
    /// `LayoutMotionTween` for long jumps so hosts can rely on smooth transitions
    /// without opting in case-by-case.
    fn layout_motion_interpolation(&self) -> bool {
        false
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

    /// Applies dirty leaf-only binding updates directly to `retained` and the
    /// cached `ViewTree`, bypassing full re-lowering when supported.
    fn try_drain_leaf_fast_path(
        &mut self,
        _retained: &mut crate::retained_tree::RetainedTree,
    ) -> Option<Arc<ViewTree>> {
        None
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
    /// register same-device `Rgba8Unorm` (SDR) and `Rgba16Float` (HDR) textures
    /// for GPU-side composition in this Vello scene. It also exposes
    /// [`crate::app::CanvasContext::device_arc`] /
    /// [`crate::app::CanvasContext::queue_arc`] for background work. Vello 0.11
    /// copies registered images into its `Rgba8Unorm` atlas (HDR sources get a
    /// GPU tone-map copy first); this avoids CPU readback but is not zero-copy
    /// into the atlas.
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
    /// `Moved` is delivered for hover movement too, not only during drags.
    fn on_canvas_pointer_event(&mut self, _canvas_id: &str, _event: CanvasPointerEvent) -> bool {
        false
    }

    /// Like `on_canvas_pointer_event`, supplying the canvas's scene `CanvasBounds`.
    fn on_canvas_pointer_event_with_bounds(
        &mut self,
        canvas_id: &str,
        event: CanvasPointerEvent,
        _bounds: CanvasBounds,
    ) -> bool {
        self.on_canvas_pointer_event(canvas_id, event)
    }

    /// Receive scroll-wheel input over a canvas in slot-local logical
    /// coordinates. Returning `true` consumes the wheel delta so underlying
    /// scroll containers do not also scroll.
    fn on_canvas_scroll(&mut self, _canvas_id: &str, _event: CanvasScrollEvent) -> bool {
        false
    }

    /// Like `on_canvas_scroll`, supplying the canvas's scene `CanvasBounds`.
    fn on_canvas_scroll_with_bounds(
        &mut self,
        canvas_id: &str,
        event: CanvasScrollEvent,
        _bounds: CanvasBounds,
    ) -> bool {
        self.on_canvas_scroll(canvas_id, event)
    }

    /// Receive a native multi-touch gesture (pinch/pan/rotate) over a canvas
    /// at the last known pointer position. Returning `true` consumes it.
    fn on_canvas_gesture(&mut self, _canvas_id: &str, _event: CanvasGestureEvent) -> bool {
        false
    }

    /// Notifies when a canvas acquires or loses pointer focus. Focus is
    /// claimed by consuming a pointer Down on the canvas and is cleared when
    /// a pointer Down lands outside every canvas slot.
    fn on_canvas_focus_changed(&mut self, _canvas_id: &str, _focused: bool) {}

    /// Receive keyboard input while a canvas holds pointer focus. Returning
    /// `true` consumes the key so global shortcuts and focused widgets do not
    /// also act on it.
    fn on_canvas_key_event(&mut self, _canvas_id: &str, _event: CanvasKeyEvent) -> bool {
        false
    }

    /// Receive IME preedit composition and committed text while a canvas
    /// holds pointer focus. Returning `true` consumes the event.
    fn on_canvas_ime_event(&mut self, _canvas_id: &str, _event: CanvasImeEvent) -> bool {
        false
    }

    /// Declares the active text cursor / caret area for IME candidate window
    /// positioning while a canvas holds pointer focus. Returning `Some((x, y, width, height))`
    /// in slot-local logical coordinates enables system IME input and anchors the
    /// candidate popup; returning `None` keeps standard canvas input without IME.
    fn canvas_ime_cursor_area(&self, _canvas_id: &str) -> Option<(f64, f64, f64, f64)> {
        None
    }

    /// Declares the cursor icon to show while the pointer hovers a canvas
    /// slot (for example resize edges inside a timeline). Coordinates are
    /// window-logical pixels, matching the positions delivered through
    /// `on_canvas_pointer_event`. Returning `None` keeps the
    /// widget-determined cursor.
    fn canvas_cursor(
        &self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
    ) -> Option<winit::window::CursorIcon> {
        None
    }

    /// Cursor requested for a canvas slot, including named custom cursors.
    ///
    /// The default delegates to [`Self::canvas_cursor`] and wraps its icon, so
    /// apps overriding only the older hook keep their exact behavior. Override
    /// this hook to return [`CanvasCursorSpec::Named`] with the `name` of a
    /// cursor registered through [`Self::custom_cursors`] — for example a pen,
    /// eyedropper, orbit, or roto-brush-size cursor. Unknown names fall back to
    /// the normal widget cursor; they are not an error.
    fn canvas_cursor_spec(
        &self,
        canvas_id: &str,
        x: f64,
        y: f64,
    ) -> Option<crate::app::CanvasCursorSpec> {
        self.canvas_cursor(canvas_id, x, y)
            .map(crate::app::CanvasCursorSpec::Icon)
    }

    /// Opt a canvas into `CursorGrabMode::Locked` for drags started on it.
    ///
    /// When this returns `true` and a pointer button is held on a consumed
    /// Down event, Ame hides the cursor, grabs it in locked mode, and delivers
    /// unclamped raw relative motion as [`AmeEvent::PointerLockDelta`] plus
    /// [`CanvasPointerEvent::delta_x`] / [`CanvasPointerEvent::delta_y`] until
    /// release. Returning `false` (the default) leaves the existing confined
    /// drag path for text selection and widget scrubbing untouched.
    ///
    /// Ame falls back to `CursorGrabMode::Confined` on platforms that reject
    /// locked mode; raw deltas are best-effort on that path.
    fn canvas_pointer_lock_requested(&self, _canvas_id: &str) -> bool {
        false
    }

    /// Declares a dynamic native tooltip for the current pointer position
    /// inside a canvas slot (REQ-724). Coordinates `x`/`y` are slot-local
    /// logical pixels, matching `on_canvas_pointer_event`. Returning `Some(text)`
    /// displays AmeUI's standard delayed tooltip near the cursor; returning `None`
    /// hides it (falling back to any static `CanvasAccessibilityItem::tooltip`).
    fn canvas_tooltip(&self, _canvas_id: &str, _x: f64, _y: f64) -> Option<String> {
        None
    }

    /// Window for coalescing canvas `Moved` events, in milliseconds. `None`
    /// disables coalescing (every motion sample is delivered immediately).
    /// The default 8 ms is one frame at 120 Hz and keeps 1000 Hz pointers from
    /// forcing a repaint per sample.
    fn canvas_move_coalescing_ms(&self) -> Option<f64> {
        Some(8.0)
    }

    /// Declares a canvas slot's content for screen readers: one entry per
    /// meaningful element (clip, note, marker) with canvas-local logical
    /// bounds. Items expose their role's actions (click, increment/decrement,
    /// set value, focus) to AccessKit and keyboard navigation. Return an empty
    /// `Vec` to keep a canvas opaque (the default).
    fn canvas_accessibility_items(&self, _canvas_id: &str) -> Vec<CanvasAccessibilityItem> {
        Vec::new()
    }

    /// Handles an accessibility or keyboard-focus action on an item declared by
    /// [`Self::canvas_accessibility_items`]. Return `true` if handled (requests
    /// a redraw).
    fn on_canvas_item_action(
        &mut self,
        _canvas_id: &str,
        _item_index: usize,
        _item: &CanvasAccessibilityItem,
        _action: CanvasAccessibilityAction,
    ) -> bool {
        false
    }

    /// Starts a typed drag-and-drop payload from a canvas at canvas-local `(x, y)`.
    fn begin_canvas_drag(
        &mut self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
    ) -> Option<crate::cross_window_dnd::TypedPayload> {
        None
    }

    /// Typed payload keys this app's windows accept from other Ame windows.
    /// Advertised to the cross-window DnD broker when a window registers.
    fn cross_window_drag_types(&self) -> Vec<crate::cross_window_dnd::PayloadType> {
        Vec::new()
    }

    /// Queries whether a canvas accepts `payload` at canvas-local `(x, y)`.
    fn accepts_canvas_payload(
        &self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
        _payload: &crate::cross_window_dnd::TypedPayload,
    ) -> bool {
        false
    }

    /// Delivers a dropped `TypedPayload` to a canvas at canvas-local `(x, y)`.
    fn on_canvas_drop(
        &mut self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
        _payload: crate::cross_window_dnd::TypedPayload,
    ) -> bool {
        false
    }

    /// Opt in to host-owned text undo/redo instead of widget-local history (REQ-692).
    fn integrates_text_edit_undo(&self) -> bool {
        false
    }

    /// Receives a text edit commit with grouping hint when `integrates_text_edit_undo` is true.
    fn on_text_edit_commit(&mut self, _record: TextEditUndoRecord) {}

    /// Handles Cmd/Ctrl+Z or Cmd/Ctrl+Shift+Z/Y when `integrates_text_edit_undo` is true.
    fn on_text_edit_undo_request(
        &mut self,
        _view_id: crate::view::ViewId,
        _action: TextEditUndoAction,
    ) -> bool {
        false
    }

    /// Whether a canvas slot's recorded scene must be re-recorded this frame.
    /// Returning `false` replays the cached scene and skips the `draw_canvas`
    /// callback entirely, so idle canvases cost neither host CPU time nor
    /// recording work. Ame still re-records whenever the slot's geometry or
    /// scale factor changes. Default: `true` (redraw every frame).
    fn canvas_scene_dirty(&self, _canvas_id: &str) -> bool {
        true
    }

    /// Non-destructive per-canvas scene revision (#111). When this returns a
    /// non-zero revision (or changes from the last drawn revision), the renderer
    /// compares revisions without mutating host state inside a `&self` query.
    fn canvas_scene_revision(&self, _canvas_id: &str) -> Option<u64> {
        None
    }

    /// Build context-menu items at right-click time for a Canvas slot (#115).
    fn on_canvas_context_menu(
        &mut self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
    ) -> Vec<crate::view::ContextMenuItem> {
        Vec::new()
    }

    /// Receives the live [`crate::app::WindowManager`] once the native event loop is ready.
    fn on_window_manager_ready(&mut self, _manager: crate::app::WindowManager) {}

    /// Chooses window configuration for a named window key (`"main"` for primary).
    fn window_config_for(&self, key: &str) -> WindowConfig {
        if key == crate::app::PRIMARY_WINDOW_KEY {
            self.window_config()
        } else {
            WindowConfig {
                title: key.to_owned(),
                ..WindowConfig::default()
            }
        }
    }

    /// Builds the UI tree for a named secondary window key.
    fn window_view_with_state(&mut self, _key: &str, state: &mut ViewStateStore) -> View {
        self.view_with_state(state)
    }

    /// Handles a message sent to a managed window via [`crate::app::WindowManager::send_to_window`].
    fn on_window_message(&mut self, _key: &str, message: &str) {
        self.on_event(&AmeEvent::AppMessage(message.to_owned()));
    }

    /// Decides whether closing a named managed window should proceed.
    fn on_window_close_requested(&mut self, key: &str) -> bool {
        if key == crate::app::PRIMARY_WINDOW_KEY {
            self.on_close_requested()
        } else {
            true
        }
    }
}

#[cfg(test)]
#[path = "tests/traits_tests.rs"]
mod tests;
