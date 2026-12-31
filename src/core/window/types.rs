use std::{collections::HashMap, sync::Arc};

use accesskit_winit::{Adapter as AccessKitAdapter, Event as AccessKitEvent};
use vello::util::{RenderContext, RenderSurface};
use winit::{event_loop::EventLoopProxy, window::Window};

#[cfg(any(target_os = "android", target_os = "ios"))]
use super::TwoFingerTouchGestures;
#[cfg(target_os = "macos")]
use super::native_stylus;
use super::{PointerDispatchProfile, interaction_state, multi_window_host, native_hotkey};
use crate::app::{App, CanvasContext, FrameMetrics, Viewport, WindowConfig};
use crate::core::engine::Engine;
use crate::event::{AmeEvent, KeyModifiers};
use crate::state::{StateContext, ViewStateStore};
use crate::view::ActionRegistry;
use crate::wasm_time::Instant;
use crate::widgets::WidgetRenderer;

pub(crate) enum RuntimeEvent {
    StateChanged,
    ViewportInsetsChanged,
    AppMessage(String),
    AssetReady(crate::asset::AssetKey),
    /// A background task changed status; delivered to the app and acknowledged
    /// so finished snapshots do not accumulate in the task manager.
    TaskUpdated(crate::task::TaskId),
    Accessibility(AccessKitEvent),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(feature = "tray"), allow(dead_code))]
    NativeMenuAction(String),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(feature = "tray"), allow(dead_code))]
    TrayIconActivated,
    #[cfg(target_os = "macos")]
    NativeStylusPointer {
        phase: crate::event::StylusPointerPhase,
        pointer_id: u64,
        x: f64,
        y: f64,
        button: Option<crate::event::PointerButton>,
        pressure: Option<f32>,
        tilt: Option<[f32; 2]>,
    },
    /// An OS-global hotkey chord was pressed. Produced by
    /// `native_hotkey::NativeHotkeyMonitor` on macOS (AppKit monitor) and
    /// Linux (X11 `XGrabKey`); other targets never construct it, but the
    /// variant stays available for the shared handler.
    #[allow(dead_code)]
    GlobalHotkey {
        chord_id: u32,
    },
    WindowCommand(crate::app::WindowCommand),
    SmokeStep,
    /// A text-input overlay forwarded preedit/commit event; replayed as a
    /// `WindowEvent::Ime` so the shared editing pipeline handles it.
    ImeInput(crate::platform::AndroidImeEvent),
}

impl From<AccessKitEvent> for RuntimeEvent {
    fn from(event: AccessKitEvent) -> Self {
        Self::Accessibility(event)
    }
}

pub(crate) trait ClipboardAccess {
    fn get_text(&mut self) -> Result<Option<String>, String>;
    fn set_text(&mut self, text: String) -> Result<(), String>;

    /// HTML variant of the clipboard. Hosts that do not implement it return
    /// an error (the default); the system clipboard (macOS/Windows/Linux)
    /// delivers real `text/html` data. Plain-text paste intentionally stays
    /// on the text path (passwords must not bypass the text password guard),
    /// so the window pump does not call these yet — hosts use
    /// `ame_ui::clipboard::Clipboard::read_html` / `write_html`. They are kept
    /// on the trait so rich-paste hosts can implement the seam.
    #[allow(dead_code)]
    fn get_html(&mut self) -> Result<Option<String>, String> {
        Err("HTML clipboard is not implemented for this host".to_owned())
    }

    /// HTML variant of the clipboard. Hosts that do not implement it return
    /// an error (the default). See `get_html` for why the window pump does
    /// not call this yet.
    #[allow(dead_code)]
    fn set_html(&mut self, html: String) -> Result<(), String> {
        let _ = html;
        Err("HTML clipboard is not implemented for this host".to_owned())
    }

    /// RTF variant of the clipboard. Hosts without rich-text clipboard support
    /// return the default error.
    #[allow(dead_code)]
    fn get_rtf(&mut self) -> Result<Option<String>, String> {
        Err("RTF clipboard is not implemented for this host".to_owned())
    }

    /// RTF variant of the clipboard. Hosts without rich-text clipboard support
    /// return the default error.
    #[allow(dead_code)]
    fn set_rtf(&mut self, rtf: String) -> Result<(), String> {
        let _ = rtf;
        Err("RTF clipboard is not implemented for this host".to_owned())
    }
}

pub(crate) struct AmeApplication<A> {
    pub(crate) context: RenderContext,
    // Drop the wgpu surface before the native window handle (iced#2687).
    pub(crate) surface: Option<RenderSurface<'static>>,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) accesskit_adapter: Option<AccessKitAdapter>,
    pub(crate) event_loop_proxy: Option<EventLoopProxy<RuntimeEvent>>,
    #[cfg(target_os = "macos")]
    pub(crate) stylus_monitor: Option<native_stylus::NativeStylusMonitor>,
    pub(crate) hotkey_monitor: Option<native_hotkey::NativeHotkeyMonitor>,
    pub(crate) app_event_sender_ready: bool,
    pub(crate) accessibility_active: bool,
    pub(crate) accessibility_window_title: String,
    pub(crate) pending_surface_size: Option<winit::dpi::PhysicalSize<u32>>,
    pub(crate) engine: Option<Engine>,
    pub(crate) pointer_position: Option<(f64, f64)>,
    /// Last known touch position in logical pixels. Wheel and gesture events
    /// carry no position, so touch-first platforms (iOS, Android) deliver
    /// them at this location.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub(crate) touch_gestures: TwoFingerTouchGestures,
    pub(crate) ime_enabled: bool,
    pub(crate) ime_composing: bool,
    pub(crate) canvases_pre_dispatched_gesture: bool,
    pub(crate) last_ime_commit_at: Option<std::time::Instant>,
    pub(crate) modifiers: KeyModifiers,
    /// REQ-461: per-window state for two-stroke, scope-filtered key sequences.
    pub(crate) key_sequences: crate::key_sequence::KeySequenceMatcher<String>,
    pub(crate) shortcut_sequences:
        crate::shortcut_sequence::SequenceMatcher<crate::event::Shortcut, String>,
    /// Text-selection gesture machine (cancel as one unit on focus loss).
    pub(crate) text_selection: interaction_state::TextSelectionMachine,
    /// Space-pan / pointer-capture machine (cancel as one unit on focus loss).
    pub(crate) pointer_gestures: interaction_state::PointerGestureMachine,
    pub(crate) canvas_pointer_capture: Option<CanvasPointerCapture>,
    pub(crate) outbound_pointer_capture: crate::platform::PointerCaptureController,
    pub(crate) canvas_move_coalescer: crate::app::CanvasMoveCoalescer,
    pub(crate) canvas_move_window_start: Option<crate::wasm_time::Instant>,
    pub(crate) canvas_pointer_focus: Option<String>,
    pub(crate) hovered_canvas: Option<String>,
    pub(crate) last_native_surfaces: std::collections::HashSet<String>,
    pub(crate) last_canvas_click: Option<CanvasClickState>,
    pub(crate) last_focused_text: Option<crate::view::NodePath>,
    pub(crate) app: A,
    pub(crate) window_config: Option<WindowConfig>,
    pub(crate) applied_window_title: Option<String>,
    pub(crate) widgets: WidgetRenderer,
    pub(crate) actions: ActionRegistry,
    pub(crate) clipboard: Option<Box<dyn ClipboardAccess>>,
    pub(crate) state_context: StateContext,
    pub(crate) view_state: ViewStateStore,
    pub(crate) last_view_tree: Option<Arc<crate::view::ViewTree>>,
    pub(crate) view_dependencies_complete: bool,
    pub(crate) tracked_view_state_ids: std::collections::HashSet<crate::state::StateId>,
    pub(crate) last_node_count: usize,
    pub(crate) last_layout_scale_bits: Option<u32>,
    pub(crate) last_resize_redraw: Option<Instant>,
    pub(crate) resize_redraw_due: Option<Instant>,
    /// Last ime_allowed value pushed to the OS (REQ-393): repeated calls
    /// destabilize IME composition on some platforms.
    pub(crate) last_ime_allowed: Option<bool>,
    /// Last OS theme dark-mode flag delivered via `SystemThemeChanged`.
    pub(crate) last_system_theme_dark: Option<bool>,
    /// Last ime_purpose pushed to the OS (REQ-393): avoid redundant calls every frame.
    pub(crate) last_ime_purpose: Option<winit::window::ImePurpose>,
    /// Last ime_cursor_area pushed to the OS (REQ-393), in physical pixels.
    pub(crate) last_ime_cursor_area: Option<(f64, f64, f64, f64)>,
    pub(crate) caret_blink_due: Option<Instant>,
    pub(crate) canvas_redraw_due: Option<Instant>,
    pub(crate) animation_redraw_due: Option<Instant>,
    pub(crate) drag_autoscroll_due: Option<Instant>,
    pub(crate) app_tick_due: Option<Instant>,
    pub(crate) window_mapped: bool,
    pub(crate) surface_stall_count: u32,
    pub(crate) gpu_recovery: crate::platform::GpuRecoveryTracker,
    pub(crate) canvas_only_redraw: bool,
    pub(crate) window_occluded: bool,
    pub(crate) startup_error: Option<String>,
    pub(crate) tray_standby: bool,
    pub(crate) window_suspended: bool,
    /// Expiry of the soonest `TextField` debounce window (`debounce_ms`).
    pub(crate) debounce_due: Option<Instant>,
    /// Latest pending debounced change per node id: `(expiries, value)`.
    pub(crate) text_change_debounces:
        std::collections::HashMap<crate::view::ViewId, (Instant, String)>,
    pub(crate) event_entry_instant: Instant,
    pub(crate) pending_input_releases: PendingInputReleaseStats,
    /// Pending custom cursor registrations: (name, rgba, width, height,
    /// hotspot_x, hotspot_y). Created on the event loop once a window exists.
    pub(crate) pending_custom_cursors: Vec<(String, Vec<u8>, u16, u16, u16, u16)>,
    /// Custom cursors created from `pending_custom_cursors`, keyed by name.
    pub(crate) custom_cursors: HashMap<String, winit::window::CustomCursor>,
    /// Active named cursor: (name, Cursor to apply before the window paints).
    pub(crate) frame_index: u64,
    pub(crate) last_presented_frame: Option<Instant>,
    pub(crate) last_frame_metrics: Option<FrameMetrics>,
    pub(crate) task_manager: Option<crate::task::TaskManager>,
    pub(crate) profile_pointer_dispatch: bool,
    pub(crate) pointer_dispatch_profile: PointerDispatchProfile,
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
    pub(crate) native_menu: Option<muda::Menu>,
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    pub(crate) tray_icon: Option<tray_icon::TrayIcon>,
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    pub(crate) last_tray_spec: Option<crate::dynamic_tray::TraySpec>,
    #[cfg(any(
        target_os = "linux",
        all(feature = "tray", any(target_os = "macos", target_os = "windows"))
    ))]
    pub(crate) last_native_menus: Vec<crate::app::NativeMenu>,
    pub(crate) slider_undo_coalescer: crate::undo_coalesce::UndoCoalescer<f32>,
    pub(crate) color_undo_coalescer: crate::undo_coalesce::UndoCoalescer<String>,
    pub(crate) multi_window: multi_window_host::MultiWindowHost,
    pub(crate) smoke: Option<super::smoke::NativeSmokeSession>,
}

#[derive(Clone, Copy)]
pub(crate) struct ActiveTouch {
    pub(crate) pointer_id: u64,
    pub(crate) pressure: Option<f32>,
    pub(crate) start_x: f64,
    pub(crate) start_y: f64,
    pub(crate) last_x: f64,
    pub(crate) last_y: f64,
    pub(crate) move_delta_x: f64,
    pub(crate) move_delta_y: f64,
    pub(crate) scroll_can_x: bool,
    pub(crate) scroll_can_y: bool,
    pub(crate) scrolling: bool,
    pub(crate) down_dispatched: bool,
}

/// One-frame window of primary pointer releases pending their first present
/// after the release; used to populate `FrameMetrics` latency fields in the
/// RedrawRequested path.
#[derive(Clone, Copy, Default)]
pub(crate) struct PendingInputReleaseStats {
    pub(crate) started: Option<Instant>,
    pub(crate) count: Option<u32>,
    pub(crate) dispatch_ms: Option<f64>,
    pub(crate) pre_dispatch_ms: Option<f64>,
    pub(crate) app_event_ms: Option<f64>,
    pub(crate) widget_dispatch_ms: Option<f64>,
    pub(crate) to_present_ms: Option<f64>,
    pub(crate) to_redraw_start_ms: Option<f64>,
    pub(crate) redraw_started: Option<Instant>,
    pub(crate) redraw_to_present_return_ms: Option<f64>,
}

impl PendingInputReleaseStats {
    pub(crate) fn record_app_event(&mut self, app_event_ms: f64) {
        self.app_event_ms = Some(self.app_event_ms.unwrap_or(0.0) + app_event_ms);
    }

    pub(crate) fn record_release(
        &mut self,
        started: Instant,
        pre_dispatch_ms: f64,
        dispatch_ms: f64,
    ) {
        let first = self.started.unwrap_or(started);
        self.started = Some(first);
        self.count = Some(self.count.unwrap_or(0) + 1);
        self.dispatch_ms = Some(self.dispatch_ms.unwrap_or(0.0) + dispatch_ms);
        self.widget_dispatch_ms = Some(self.widget_dispatch_ms.unwrap_or(0.0) + dispatch_ms);
        self.pre_dispatch_ms = Some(self.pre_dispatch_ms.unwrap_or(0.0) + pre_dispatch_ms);
    }

    /// Redraw callback began; freeze the release-to-redraw span.
    pub(crate) fn note_redraw_started(&mut self) {
        let redraw_started = Instant::now();
        self.redraw_started = Some(redraw_started);
        if let Some(started) = self.started {
            self.to_redraw_start_ms = Some(
                redraw_started
                    .saturating_duration_since(started)
                    .as_secs_f64()
                    * 1000.0,
            );
        }
    }

    /// Called when a frame is presented; freeze the spans that end here.
    pub(crate) fn note_presented(&mut self) {
        let now = Instant::now();
        if let Some(started) = self.started {
            self.to_present_ms =
                Some(now.saturating_duration_since(started).as_secs_f64() * 1000.0);
        }
        if let Some(redraw_started) = self.redraw_started {
            self.redraw_to_present_return_ms =
                Some(now.saturating_duration_since(redraw_started).as_secs_f64() * 1000.0);
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextClickState {
    pub(crate) at: Instant,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) field_id: crate::view::ViewId,
    pub(crate) count: u8,
}

#[derive(Clone)]
pub(crate) struct CanvasPointerCapture {
    pub(crate) canvas_id: String,
    pub(crate) pointer_id: Option<u64>,
    pub(crate) kind: crate::app::CanvasPointerKind,
    pub(crate) last_x: f64,
    pub(crate) last_y: f64,
    /// Accumulated raw `DeviceEvent::MouseMotion` delta awaiting delivery to
    /// the app while a canvas holds a locked pointer grab (REQ-543).
    pub(crate) raw_delta_x: f64,
    pub(crate) raw_delta_y: f64,
}

/// Bridges the renderer's canvas slots to the app: draws dirty slots and
/// reports cached-scene reuse for clean ones.
pub(crate) struct RuntimeCanvasDispatch<'a, 'b, 'c, A: App> {
    pub(crate) app: &'a mut A,
    pub(crate) context: &'a mut CanvasContext<'b>,
    pub(crate) viewport: Viewport,
    pub(crate) tree: &'c crate::view::ViewTree,
    pub(crate) record_ms: &'a mut f64,
}

impl<A: App> crate::app::CanvasSlotDispatch for RuntimeCanvasDispatch<'_, '_, '_, A> {
    fn draw(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        let started = Instant::now();
        self.app.draw_canvas(
            canvas_id,
            scene,
            bounds,
            self.context,
            self.viewport,
            self.tree,
        );
        *self.record_ms += started.elapsed().as_secs_f64() * 1000.0;
        for error in self.context.take_errors() {
            self.app.on_canvas_draw_error(canvas_id, &error);
            self.app.on_event(&AmeEvent::CanvasDrawError {
                canvas_id: canvas_id.to_owned(),
                error,
            });
        }
    }

    fn scene_dirty(&self, canvas_id: &str) -> bool {
        self.app.canvas_scene_dirty(canvas_id)
    }

    fn scene_revision(&self, canvas_id: &str) -> Option<u64> {
        self.app.canvas_scene_revision(canvas_id)
    }

    fn accessibility_items(&self, canvas_id: &str) -> Vec<crate::app::CanvasAccessibilityItem> {
        self.app.canvas_accessibility_items(canvas_id)
    }

    fn take_dynamic_tooltip(&mut self, _canvas_id: &str) -> Option<Option<String>> {
        self.context.take_tooltip()
    }
}

/// Consecutive canvas click tracking for double/triple click delivery.
pub(crate) struct CanvasClickState {
    pub(crate) canvas_id: String,
    pub(crate) at: Instant,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) count: u32,
}
