#![allow(dead_code)]
//! Native client-side-decoration (CSD) bridge for AmeUI windows (macOS).
//!
//! The pure policy lives in [`crate::csd_window`]; this module is the thin host
//! adapter that turns a validated [`CsdSpec`] into AppKit calls and answers the
//! one input question the pointer dispatcher needs: *may this press drag the
//! window?*
//!
//! Nothing here changes behaviour unless an app explicitly opts in with
//! `WindowConfig { csd: true, titlebar_hidden: true, .. }`. All other apps keep
//! their native chrome and their existing pointer routing.
//!
//! # What is installed on macOS
//!
//! * `NSView.setWantsLayer(true)` — required, not cosmetic. CSD hides the
//!   titlebar so winit builds a **borderless** `NSWindow`; wgpu installs its
//!   `CAMetalLayer` as a *sublayer* of the view's backing layer, and a borderless
//!   view is not reliably layer-backed on its own. Without this one call the
//!   chrome is pixel-perfect but the entire content area is blank.
//! * `NSWindow.setOpaque(false)` + a `clearColor` background so the clipped
//!   corner pixels are genuinely transparent, plus `setHasShadow(true)` for
//!   AppKit's native soft drop shadow.
//! * The backing layer of winit's `NSView` gets `cornerRadius` and
//!   `masksToBounds`, which clips the Vello metal drawable into a real rounded
//!   rectangle. We set these via raw Objective-C messages so no extra Rust
//!   binding crate (`objc2-quartz-core`) is required.
//! * The native titlebar stays hidden: winit created the window with
//!   `with_decorations(false)` because `titlebar_hidden` is set, and this
//!   module never re-adds a style-mask title.
//!
//! # Never replace the layer or mark it non-opaque
//!
//! We enable layer-backing but NEVER assign a new `layer` (`setLayer:`) and
//! NEVER set `opaque = false` on the existing layer. wgpu's CAMetalLayer lives
//! as a sublayer of the view's backing layer; making that backing layer
//! non-opaque stops the sublayer's drawable from compositing, which blanks all
//! content while leaving the chrome intact. Window transparency is safe; layer
//! opacity is not. If AppKit exposes no backing layer we fail closed: the
//! transparency and native shadow still apply, with square corners.
//!
//! # Honest residual
//!
//! The soft shadow is AppKit's window shadow, which follows the window's alpha
//! silhouette on modern macOS but is not a pixel-exact Gaussian of the rounded
//! rectangle. Corner antialiasing is CoreAnimation's, not the renderer's.

use crate::app::WindowConfig;
use crate::csd_window::{CsdSpec, Shadow};

/// Radius used when config validation fails, matching `WindowConfig::default`.
pub(crate) const DEFAULT_CSD_CORNER_RADIUS: f32 = 14.0;
/// Shadow default used when config validation fails.
pub(crate) const DEFAULT_CSD_SHADOW: bool = true;

/// Spec used when a configured value is invalid. Constructed literally so the
/// fallback itself can never panic.
fn fallback_spec() -> CsdSpec {
    CsdSpec {
        corner_radius: DEFAULT_CSD_CORNER_RADIUS,
        shadow: DEFAULT_CSD_SHADOW.then(Shadow::default_drop_shadow),
    }
}

/// Converts a configured corner radius into a CoreAnimation-safe value.
fn sanitize_corner_radius(corner_radius: f32) -> f64 {
    if corner_radius.is_finite() {
        f64::from(corner_radius.max(0.0))
    } else {
        0.0
    }
}

/// Validate the declared CSD fields, logging once and falling back to the safe
/// defaults. Called at window creation time.
pub(crate) fn validated_spec_or_default(config: &WindowConfig) -> CsdSpec {
    match CsdSpec::new(config.csd_corner_radius, config.csd_shadow) {
        Ok(spec) => spec,
        Err(error) => {
            eprintln!(
                "Ame UI ignored invalid CSD configuration ({error}); \
                 falling back to a 14.0px radius with shadow"
            );
            fallback_spec()
        }
    }
}

/// Same validation without logging, for the pointer hot path. Startup already
/// reported an invalid spec once; repeating it per mouse press would be noise.
pub(crate) fn spec_from_config(config: &WindowConfig) -> CsdSpec {
    CsdSpec::new(config.csd_corner_radius, config.csd_shadow).unwrap_or_else(|_| fallback_spec())
}

/// Pure drag predicate. A press may start an OS window drag only when CSD is
/// actually active, the button is primary/left, no interactive widget was hit,
/// and the point is not in a rounded-corner cutout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DragStartQuery {
    pub(crate) csd_active: bool,
    pub(crate) spec: CsdSpec,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) widget_hit: bool,
    pub(crate) left_button: bool,
}

#[inline]
pub(crate) fn should_start_drag(query: DragStartQuery) -> bool {
    query.csd_active
        && query.left_button
        && !query.widget_hit
        && !query.spec.outside_visible_shape(
            query.x as f32,
            query.y as f32,
            query.width,
            query.height,
        )
}

/// Maps a logical pointer position on an active CSD window border to the
/// corresponding [`winit::window::ResizeDirection`].
#[inline]
pub(crate) fn resize_direction_at(
    csd_active: bool,
    width: f32,
    height: f32,
    x: f64,
    y: f64,
) -> Option<winit::window::ResizeDirection> {
    if !csd_active {
        return None;
    }
    let edge = crate::csd_window::resize_edge_at(
        x as f32,
        y as f32,
        width,
        height,
        crate::csd_window::DEFAULT_RESIZE_BORDER,
    )?;
    Some(match edge {
        crate::csd_window::ResizeEdge::North => winit::window::ResizeDirection::North,
        crate::csd_window::ResizeEdge::South => winit::window::ResizeDirection::South,
        crate::csd_window::ResizeEdge::East => winit::window::ResizeDirection::East,
        crate::csd_window::ResizeEdge::West => winit::window::ResizeDirection::West,
        crate::csd_window::ResizeEdge::NorthEast => winit::window::ResizeDirection::NorthEast,
        crate::csd_window::ResizeEdge::NorthWest => winit::window::ResizeDirection::NorthWest,
        crate::csd_window::ResizeEdge::SouthEast => winit::window::ResizeDirection::SouthEast,
        crate::csd_window::ResizeEdge::SouthWest => winit::window::ResizeDirection::SouthWest,
    })
}

/// Hover cursor icon matching a CSD window resize edge or corner.
#[inline]
pub(crate) fn resize_cursor_icon(
    direction: winit::window::ResizeDirection,
) -> winit::window::CursorIcon {
    match direction {
        winit::window::ResizeDirection::East | winit::window::ResizeDirection::West => {
            winit::window::CursorIcon::EwResize
        }
        winit::window::ResizeDirection::North | winit::window::ResizeDirection::South => {
            winit::window::CursorIcon::NsResize
        }
        winit::window::ResizeDirection::NorthWest | winit::window::ResizeDirection::SouthEast => {
            winit::window::CursorIcon::NwseResize
        }
        winit::window::ResizeDirection::NorthEast | winit::window::ResizeDirection::SouthWest => {
            winit::window::CursorIcon::NeswResize
        }
    }
}

/// Install native CSD on a live winit window. macOS only; other targets are a
/// no-op so callers need no `cfg` of their own.
#[cfg(target_os = "macos")]
pub(crate) fn apply_native_csd(
    window: &winit::window::Window,
    spec: CsdSpec,
) -> Result<(), String> {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_app_kit::NSView;
    use objc2_foundation::MainThreadMarker;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if MainThreadMarker::new().is_none() {
        return Err("CSD must be applied on the main thread".to_owned());
    }

    let handle = window
        .window_handle()
        .map_err(|error| format!("failed to get native window handle: {error}"))?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("winit did not provide an AppKit window handle".to_owned());
    };

    // SAFETY: winit owns this live NSView for at least as long as `window`.
    let view: &NSView = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
    let Some(native_window) = view.window() else {
        return Err("winit's AppKit view is not attached to a window".to_owned());
    };

    // CSD hides the titlebar, so winit created a BORDERLESS NSWindow. A
    // borderless view is not reliably layer-backed; wgpu keeps its CAMetalLayer
    // as a *sublayer* of the view's backing layer, so without this call the
    // AppKit chrome is perfect but the whole Vello content area is blank.
    // SAFETY: `view` is a live NSView from winit, on the main event-loop thread.
    unsafe {
        let _: () = msg_send![view, setWantsLayer: true];
    }

    // `native_window` is a live NSWindow owned by winit; these documented
    // AppKit property setters are safe and cannot outlive the receiver.
    native_window.setOpaque(false);
    native_window.setHasShadow(spec.shadow.is_some());

    // NSColor.clearColor is a stable AppKit class method. Look the class up
    // dynamically (instead of `class!`) so a missing class returns early
    // rather than panicking; the feature-gated Rust binding is not needed.
    if let Some(color_class) = AnyClass::get(c"NSColor") {
        // SAFETY: `clearColor` is a valid class method on the live NSColor
        // class; it returns an autoreleased shared NSColor for this call.
        let clear: *mut AnyObject = unsafe { msg_send![color_class, clearColor] };
        if !clear.is_null() {
            // SAFETY: `clear` is a non-null NSColor instance and
            // `setBackgroundColor:` takes exactly such an object; the native
            // window is still alive for this synchronous call.
            unsafe {
                let _: () = msg_send![&*native_window, setBackgroundColor: clear];
            }
        }
    }

    // SAFETY: `layer` is owned by the live view and remains valid for the
    // duration of these synchronous, documented CALayer property setters.
    let layer: *mut AnyObject = unsafe { msg_send![view, layer] };
    if layer.is_null() {
        // Fail closed: transparency + native shadow above still apply; only
        // the precise rounded clip is unavailable on this OS/backend.
        return Ok(());
    }
    // Clamp defensively (CsdSpec is already validated) so no NaN reaches
    // CoreAnimation. CRITICAL: do NOT also set `opaque = false` on this layer.
    // wgpu's CAMetalLayer is a sublayer of it, and a non-opaque backing layer
    // stops that sublayer's drawable from compositing — chrome perfect, content
    // blank. Window transparency is safe; layer opacity is not.
    let radius = sanitize_corner_radius(spec.corner_radius);
    // SAFETY: `layer` is a non-null, live CALayer; cornerRadius and
    // masksToBounds are standard CALayer properties taking CGFloat/Bool.
    unsafe {
        let _: () = msg_send![layer, setCornerRadius: radius];
        let _: () = msg_send![layer, setMasksToBounds: true];
    }
    Ok(())
}

/// Windows CSD bridge: disables native frame decorations, applies Windows 11
/// rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`), and enables DWM drop
/// shadow when requested (`DwmExtendFrameIntoClientArea`).
#[cfg(target_os = "windows")]
pub(crate) fn apply_native_csd(
    window: &winit::window::Window,
    spec: CsdSpec,
) -> Result<(), String> {
    use core::ffi::{c_char, c_int, c_void};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    window.set_decorations(false);

    let handle = window
        .window_handle()
        .map_err(|error| format!("failed to get native window handle: {error}"))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("winit did not provide a Win32 window handle".to_owned());
    };
    let hwnd = handle.hwnd.get() as *mut c_void;

    #[repr(C)]
    struct Margins {
        cx_left_width: c_int,
        cx_right_width: c_int,
        cy_top_height: c_int,
        cy_bottom_height: c_int,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(
            lp_lib_file_name: *const u16,
            h_file: *mut c_void,
            dw_flags: u32,
        ) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *const c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    let dwmapi_name: Vec<u16> = "dwmapi.dll"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `dwmapi.dll` is loaded only from System32; we look up
    // documented DWM functions dynamically and guard null pointers.
    unsafe {
        let dwm = LoadLibraryExW(
            dwmapi_name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if !dwm.is_null() {
            let set_attr_ptr = GetProcAddress(dwm, c"DwmSetWindowAttribute".as_ptr());
            if !set_attr_ptr.is_null() {
                type DwmSetWindowAttributeFn =
                    unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32) -> i32;
                let set_attr: DwmSetWindowAttributeFn = core::mem::transmute(set_attr_ptr);
                // DWMWA_WINDOW_CORNER_PREFERENCE = 33; DWMWCP_ROUND = 2, DWMWCP_DONOTROUND = 1.
                let pref: u32 = if spec.corner_radius > 0.0 { 2 } else { 1 };
                let _ = set_attr(hwnd, 33, (&pref as *const u32).cast(), 4);
            }
            if spec.shadow.is_some() {
                let extend_ptr = GetProcAddress(dwm, c"DwmExtendFrameIntoClientArea".as_ptr());
                if !extend_ptr.is_null() {
                    type DwmExtendFn =
                        unsafe extern "system" fn(*mut c_void, *const Margins) -> i32;
                    let extend: DwmExtendFn = core::mem::transmute(extend_ptr);
                    let margins = Margins {
                        cx_left_width: 1,
                        cx_right_width: 1,
                        cy_top_height: 1,
                        cy_bottom_height: 1,
                    };
                    let _ = extend(hwnd, &margins);
                }
            }
            let _ = FreeLibrary(dwm);
        }
    }
    Ok(())
}

/// Linux / Wayland / X11 / other targets: ensure native window decorations are
/// disabled so borderless CSD + `window.drag_window()` work consistently.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn apply_native_csd(
    window: &winit::window::Window,
    _spec: CsdSpec,
) -> Result<(), String> {
    window.set_decorations(false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_spec() -> CsdSpec {
        CsdSpec::new(20.0, true).expect("valid spec")
    }

    #[test]
    fn csd_defaults_preserve_legacy_behavior() {
        let config = WindowConfig::default();
        assert!(!config.csd);
        assert!(!config.titlebar_hidden);
        assert_eq!(config.csd_corner_radius, 14.0);
        assert!(config.csd_shadow);
        // The pure predicate is false for an app that never opted in, even on
        // an otherwise perfect drag point.
        assert!(!should_start_drag(DragStartQuery {
            csd_active: false,
            spec: active_spec(),
            width: 100.0,
            height: 100.0,
            x: 50.0,
            y: 8.0,
            widget_hit: false,
            left_button: true,
        }));
    }

    #[test]
    fn spec_validation_accepts_valid_and_rejects_invalid_values() {
        assert!(CsdSpec::new(14.0, true).is_ok());
        assert!(CsdSpec::new(0.0, false).is_ok());
        assert!(CsdSpec::new(f32::NAN, true).is_err());
        assert!(CsdSpec::new(-1.0, true).is_err());
    }

    #[test]
    fn invalid_config_falls_back_to_safe_defaults_without_panicking() {
        let config = WindowConfig {
            csd_corner_radius: f32::INFINITY,
            ..Default::default()
        };
        let spec = validated_spec_or_default(&config);
        assert_eq!(spec.corner_radius, DEFAULT_CSD_CORNER_RADIUS);
        assert_eq!(spec.shadow.map(|shadow| shadow.blur), Some(16.0));
        // The hot-path variant agrees with the startup validator.
        assert_eq!(spec_from_config(&config), spec);
    }

    #[test]
    fn sanitize_corner_radius_guards_non_finite_values() {
        assert_eq!(sanitize_corner_radius(14.0), 14.0);
        assert_eq!(sanitize_corner_radius(-4.0), 0.0);
        assert_eq!(sanitize_corner_radius(f32::INFINITY), 0.0);
        assert_eq!(sanitize_corner_radius(f32::NEG_INFINITY), 0.0);
        assert_eq!(sanitize_corner_radius(f32::NAN), 0.0);
    }

    #[test]
    fn native_csd_guards_main_thread_and_sanitizes_radius() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/core/window/csd_native.rs"
        ));
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        assert!(
            production.contains("MainThreadMarker::new().is_none()"),
            "macOS CSD AppKit calls must require the main thread"
        );
        assert!(
            production.contains("sanitize_corner_radius(spec.corner_radius)"),
            "macOS CSD must not pass non-finite corner radii to CoreAnimation"
        );
    }

    #[test]
    fn drag_requires_csd_enabled() {
        let spec = active_spec();
        assert!(!should_start_drag(DragStartQuery {
            csd_active: false,
            spec,
            width: 300.0,
            height: 200.0,
            x: 120.0,
            y: 12.0,
            widget_hit: false,
            left_button: true,
        }));
        assert!(should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width: 300.0,
            height: 200.0,
            x: 120.0,
            y: 12.0,
            widget_hit: false,
            left_button: true,
        }));
    }

    #[test]
    fn drag_requires_left_button_and_no_widget_hit() {
        let spec = active_spec();
        assert!(!should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width: 300.0,
            height: 200.0,
            x: 120.0,
            y: 12.0,
            widget_hit: false,
            left_button: false,
        }));
        assert!(!should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width: 300.0,
            height: 200.0,
            x: 120.0,
            y: 12.0,
            widget_hit: true,
            left_button: true,
        }));
        assert!(should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width: 300.0,
            height: 200.0,
            x: 120.0,
            y: 12.0,
            widget_hit: false,
            left_button: true,
        }));
    }

    #[test]
    fn drag_never_starts_in_a_rounded_corner_cutout() {
        let spec = CsdSpec::new(20.0, true).expect("valid spec");
        let (width, height) = (100.0, 100.0);
        assert!(!should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width,
            height,
            x: 1.0,
            y: 1.0,
            widget_hit: false,
            left_button: true,
        }));
        assert!(!should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width,
            height,
            x: -1.0,
            y: 50.0,
            widget_hit: false,
            left_button: true,
        }));
        assert!(should_start_drag(DragStartQuery {
            csd_active: true,
            spec,
            width,
            height,
            x: 50.0,
            y: 5.0,
            widget_hit: false,
            left_button: true,
        }));
        assert_eq!(spec.effective_corner_radius(width, height), 20.0);
    }

    /// Regression guard for the blank-content bug. Two invariants matter and
    /// both are easy to break by "simplifying" the native setup:
    ///
    /// 1. `setWantsLayer:` MUST be present. CSD makes the window borderless;
    ///    wgpu keeps its CAMetalLayer as a sublayer of the view's backing layer,
    ///    and without layer backing the chrome is perfect while content is blank.
    /// 2. `setLayer:` and `setOpaque: false` on the backing layer MUST be absent.
    ///    Replacing the layer detaches wgpu's sublayer, and marking the backing
    ///    layer non-opaque stops that sublayer compositing — again, blank
    ///    content with perfect chrome.
    ///
    /// Scanning this module's source keeps the contract enforced by `cargo test`
    /// instead of living only in a comment.
    #[test]
    fn native_csd_keeps_layer_backing_without_replacing_or_dimming_it() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/core/window/csd_native.rs"
        ));
        // Only inspect the production half: the needles are written verbatim
        // in this test, so including the test module would trip the assertions.
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        assert!(
            production.contains("msg_send![view, setWantsLayer"),
            "borderless CSD windows need layer backing or Vello content goes blank"
        );
        assert!(
            !production.contains("msg_send![view, setLayer"),
            "apply_native_csd must never replace the view's backing layer"
        );
        assert!(
            !production.contains("msg_send![layer, setOpaque"),
            "a non-opaque backing layer hides wgpu's CAMetalLayer sublayer"
        );
    }

    #[test]
    fn resize_direction_and_cursor_icon_follow_csd_edges() {
        assert_eq!(resize_direction_at(false, 400.0, 300.0, 0.0, 0.0), None);
        assert_eq!(
            resize_direction_at(true, 400.0, 300.0, 0.0, 0.0),
            Some(winit::window::ResizeDirection::NorthWest)
        );
        assert_eq!(resize_direction_at(true, 400.0, 300.0, 200.0, 150.0), None);
        assert_eq!(
            resize_cursor_icon(winit::window::ResizeDirection::West),
            winit::window::CursorIcon::EwResize
        );
        assert_eq!(
            resize_cursor_icon(winit::window::ResizeDirection::North),
            winit::window::CursorIcon::NsResize
        );
        assert_eq!(
            resize_cursor_icon(winit::window::ResizeDirection::NorthWest),
            winit::window::CursorIcon::NwseResize
        );
        assert_eq!(
            resize_cursor_icon(winit::window::ResizeDirection::NorthEast),
            winit::window::CursorIcon::NeswResize
        );
    }
}
