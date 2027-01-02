//! Soft keyboard (IME) viewport inset reporting for mobile and embedded hosts (#811).
//!
//! Mirrors [`crate::platform::safe_area_insets`]: Android Kotlin/JNI hosts push
//! `WindowInsets.Type.ime()` heights and iOS hosts push keyboard frame overlap
//! through [`set_soft_keyboard_inset`]. Bottom-anchored sheets, toolbars, and
//! scroll views can read [`soft_keyboard_inset`] or apply
//! [`SoftKeyboardInset::apply_to_viewport_insets`] to stay clear of the
//! on-screen keyboard without double-counting the bottom safe area.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Current on-screen soft keyboard occlusion reported by the host platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoftKeyboardInset {
    /// Height occluded at the bottom edge of the viewport, in logical pixels.
    pub height: u32,
    /// Duration of the OS keyboard show/hide transition in milliseconds.
    pub animation_duration_ms: u32,
    /// Whether the soft keyboard is currently visible (`height > 0`).
    pub visible: bool,
}

impl SoftKeyboardInset {
    /// A hidden keyboard state with zero occlusion.
    pub const fn hidden() -> Self {
        Self {
            height: 0,
            animation_duration_ms: 0,
            visible: false,
        }
    }

    /// Create a keyboard inset from logical pixel height and animation duration.
    pub const fn new(height: u32, animation_duration_ms: u32) -> Self {
        Self {
            height,
            animation_duration_ms,
            visible: height > 0,
        }
    }

    /// Returns `true` when the soft keyboard is visible with non-zero height.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        self.visible && self.height > 0
    }

    /// Signed height change relative to `previous` (positive when growing).
    #[must_use]
    pub const fn height_delta(self, previous: Self) -> i64 {
        self.height as i64 - previous.height as i64
    }

    /// Combined bottom inset that avoids double-counting the OS home indicator
    /// / navigation bar band when the soft keyboard covers it.
    pub fn effective_bottom_inset(&self, safe_area_bottom: u32) -> u32 {
        self.height.max(safe_area_bottom)
    }

    /// Apply this keyboard inset to viewport [`crate::view::EdgeInsets`].
    pub fn apply_to_viewport_insets(
        &self,
        insets: crate::view::EdgeInsets,
    ) -> crate::view::EdgeInsets {
        crate::view::EdgeInsets {
            bottom: self.effective_bottom_inset(insets.bottom),
            ..insets
        }
    }
}

static SOFT_KEYBOARD_INSET: RwLock<SoftKeyboardInset> = RwLock::new(SoftKeyboardInset::hidden());
static HOST_REPORTED_KEYBOARD: AtomicBool = AtomicBool::new(false);

fn store_soft_keyboard_inset(inset: SoftKeyboardInset) {
    let normalized = SoftKeyboardInset::new(inset.height, inset.animation_duration_ms);
    let changed = SOFT_KEYBOARD_INSET.write().is_ok_and(|mut guard| {
        if *guard != normalized {
            *guard = normalized;
            true
        } else {
            false
        }
    });
    if changed {
        crate::platform::notify_viewport_insets_changed();
    }
}

/// Returns the most recently reported soft keyboard inset, or zero when hidden
/// or unavailable on the current platform.
pub fn soft_keyboard_inset() -> SoftKeyboardInset {
    SOFT_KEYBOARD_INSET
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the host-reported soft keyboard inset (for example from an Android
/// `WindowInsets.Type.ime()` listener or iOS `UIKeyboardWillChangeFrameNotification`).
pub fn set_soft_keyboard_inset(inset: SoftKeyboardInset) {
    HOST_REPORTED_KEYBOARD.store(true, Ordering::Relaxed);
    store_soft_keyboard_inset(inset);
}

/// Resets the soft keyboard inset back to hidden (`height = 0`).
pub fn clear_soft_keyboard_inset() {
    HOST_REPORTED_KEYBOARD.store(false, Ordering::Relaxed);
    store_soft_keyboard_inset(SoftKeyboardInset::hidden());
}

/// Reports a keyboard inset discovered by the platform backend without marking
/// it as a host override, so native polling keeps ownership of the value.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn report_native_soft_keyboard_inset(inset: SoftKeyboardInset) {
    if !HOST_REPORTED_KEYBOARD.load(Ordering::Relaxed) {
        store_soft_keyboard_inset(inset);
    }
}

/// Polls the platform for the current soft keyboard inset when the host has not
/// pushed one explicitly. Android reads `WindowInsets.Type.ime()` through JNI;
/// iOS updates the cached inset from `UIKeyboardWillChangeFrameNotification`.
pub fn refresh_soft_keyboard_inset_from_platform() {
    #[cfg(target_os = "android")]
    {
        if HOST_REPORTED_KEYBOARD.load(Ordering::Relaxed) {
            return;
        }
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        static LAST_POLL: Mutex<Option<Instant>> = Mutex::new(None);
        if let Ok(mut guard) = LAST_POLL.lock() {
            let now = Instant::now();
            if guard.is_some_and(|last| now.duration_since(last) < Duration::from_millis(8)) {
                return;
            }
            *guard = Some(now);
        }
        if let Some(inset) = android_native_soft_keyboard_inset() {
            store_soft_keyboard_inset(inset);
        }
    }
}

#[cfg(target_os = "android")]
fn android_native_soft_keyboard_inset() -> Option<SoftKeyboardInset> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return None;
    }
    let density = app.config().density().map(|dpi| dpi as i32);
    // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let bottom_px = vm
        .attach_current_thread(|env: &mut Env<'_>| -> Result<i32, JniErr> {
            let result = (|| -> Result<i32, JniErr> {
                // SAFETY: the activity JNI pointer comes from the live AndroidApp handle and is borrowed without taking ownership.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let sdk_int = env
                    .get_static_field(
                        jni_str!("android/os/Build$VERSION"),
                        jni_str!("SDK_INT"),
                        jni_sig!("I"),
                    )?
                    .i()?;
                if sdk_int < 30 {
                    return Ok(0);
                }
                let window = env
                    .call_method(
                        &*activity,
                        jni_str!("getWindow"),
                        jni_sig!("()Landroid/view/Window;"),
                        &[],
                    )?
                    .l()?;
                if window.is_null() {
                    return Ok(0);
                }
                let decor = env
                    .call_method(
                        &window,
                        jni_str!("getDecorView"),
                        jni_sig!("()Landroid/view/View;"),
                        &[],
                    )?
                    .l()?;
                if decor.is_null() {
                    return Ok(0);
                }
                let insets = env
                    .call_method(
                        &decor,
                        jni_str!("getRootWindowInsets"),
                        jni_sig!("()Landroid/view/WindowInsets;"),
                        &[],
                    )?
                    .l()?;
                if insets.is_null() {
                    return Ok(0);
                }
                // WindowInsets.Type.ime() == 8 (API 30+).
                let ime = env
                    .call_method(
                        &insets,
                        jni_str!("getInsets"),
                        jni_sig!("(I)Landroid/graphics/Insets;"),
                        &[JValue::Int(8)],
                    )?
                    .l()?;
                if ime.is_null() {
                    return Ok(0);
                }
                let bottom = env
                    .get_field(&ime, jni_str!("bottom"), jni_sig!("I"))?
                    .i()?;
                Ok(bottom)
            })();
            if result.is_err() {
                // Leave no pending Java exception on the attached event-loop thread.
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .ok()?;
    Some(SoftKeyboardInset::new(
        android_ime_inset_from_pixels(bottom_px, density),
        0,
    ))
}

#[cfg(target_os = "ios")]
thread_local! {
    static IOS_KEYBOARD_OBSERVER: std::cell::RefCell<
        Option<
            objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>,
        >,
    > = std::cell::RefCell::new(None);
}

/// Installs the iOS keyboard-frame observer once on the main thread.
#[cfg(target_os = "ios")]
pub fn install_ios_keyboard_observer() {
    use objc2::ClassType;
    use objc2_foundation::{
        MainThreadMarker, NSNotification, NSNotificationCenter, NSNumber, NSValue,
    };
    use objc2_ui_kit::UIKeyboardWillChangeFrameNotification;
    use std::sync::Once;

    if MainThreadMarker::new().is_none() {
        return;
    }
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let handler = block2::RcBlock::new(|notification: std::ptr::NonNull<NSNotification>| {
            let Some(window_height_pt) = ios_key_window_height_pt() else {
                return;
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let notification = unsafe { notification.as_ref() };
            let Some(user_info) = (unsafe { notification.userInfo() }) else {
                return;
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let frame_key = unsafe {
                &*(objc2_ui_kit::UIKeyboardFrameEndUserInfoKey as *const _
                    as *const objc2::runtime::AnyObject)
            };
            let frame_value: *mut objc2::runtime::AnyObject =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![&*user_info, objectForKey: frame_key] };
            if frame_value.is_null() {
                return;
            }
            let frame_is_value: objc2::runtime::Bool =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![frame_value, isKindOfClass: NSValue::class()] };
            if !frame_is_value.as_bool() {
                return;
            }
            let frame: objc2_foundation::NSRect =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![frame_value, CGRectValue] };
            let duration_key = unsafe {
                &*(objc2_ui_kit::UIKeyboardAnimationDurationUserInfoKey as *const _
                    as *const objc2::runtime::AnyObject)
            };
            let duration_value: *mut objc2::runtime::AnyObject =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![&*user_info, objectForKey: duration_key] };
            let duration_ms = if duration_value.is_null() {
                0
            } else {
                let duration_is_number: objc2::runtime::Bool =
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    unsafe { objc2::msg_send![duration_value, isKindOfClass: NSNumber::class()] };
                if !duration_is_number.as_bool() {
                    0
                } else {
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    let secs: f64 = unsafe { objc2::msg_send![duration_value, doubleValue] };
                    if secs.is_finite() && secs > 0.0 {
                        (secs * 1000.0).round().min(f64::from(u32::MAX)) as u32
                    } else {
                        0
                    }
                }
            };
            let height =
                ios_keyboard_inset_from_frame(window_height_pt, frame.origin.y, frame.size.height);
            report_native_soft_keyboard_inset(SoftKeyboardInset::new(height, duration_ms));
        });
        let handler: &block2::Block<dyn Fn(std::ptr::NonNull<NSNotification>) + 'static> = &handler;
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let center = unsafe { NSNotificationCenter::defaultCenter() };
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(UIKeyboardWillChangeFrameNotification),
                None,
                None,
                handler,
            )
        };
        IOS_KEYBOARD_OBSERVER.with(|slot| {
            *slot.borrow_mut() = Some(observer);
        });
    });
}

#[cfg(target_os = "ios")]
fn ios_key_window_height_pt() -> Option<f64> {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIScreen};

    let marker = MainThreadMarker::new()?;
    let application = UIApplication::sharedApplication(marker);
    #[allow(deprecated)]
    let windows = application.windows();
    if let Some(window) = windows
        .iter()
        .find(|window| window.isKeyWindow())
        .or_else(|| windows.iter().next())
    {
        return Some(window.bounds().size.height);
    }
    Some(UIScreen::mainScreen(marker).bounds().size.height)
}

/// Convert an Android `WindowInsets.Type.ime().bottom` value (in physical
/// pixels) to logical pixels using the display density DPI (defaulting to
/// 160 dpi / 1.0x when unavailable). Negative or invalid inputs clamp to `0`.
pub fn android_ime_inset_from_pixels(ime_bottom_px: i32, density_dpi: Option<i32>) -> u32 {
    if ime_bottom_px <= 0 {
        return 0;
    }
    let scale = density_dpi
        .filter(|dpi| *dpi > 0)
        .map(|dpi| f64::from(dpi) / 160.0)
        .unwrap_or(1.0);
    let logical = (f64::from(ime_bottom_px) / scale).round();
    if logical.is_finite() && logical > 0.0 {
        logical.min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

/// Compute the logical-point bottom occlusion of an iOS keyboard frame inside a
/// window of `window_height_pt`. Handles docked, dismissed, and partially
/// off-screen frames; non-finite or non-positive inputs fail closed to `0`.
pub fn ios_keyboard_inset_from_frame(
    window_height_pt: f64,
    keyboard_min_y_pt: f64,
    keyboard_height_pt: f64,
) -> u32 {
    if !window_height_pt.is_finite()
        || !keyboard_min_y_pt.is_finite()
        || !keyboard_height_pt.is_finite()
        || window_height_pt <= 0.0
        || keyboard_height_pt <= 0.0
    {
        return 0;
    }
    let keyboard_max_y_pt = keyboard_min_y_pt + keyboard_height_pt;
    // Floating keyboards detached above the window's bottom edge do not occlude it.
    if keyboard_max_y_pt < window_height_pt {
        return 0;
    }
    let overlap_bottom = keyboard_max_y_pt.min(window_height_pt);
    let overlap_top = keyboard_min_y_pt.max(0.0);
    let overlap = (overlap_bottom - overlap_top).max(0.0);
    let rounded = overlap.round();
    if rounded.is_finite() && rounded > 0.0 {
        rounded.min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_inset_state_and_safe_area_combination() {
        let _guard = crate::platform::INSET_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear_soft_keyboard_inset();
        assert_eq!(soft_keyboard_inset(), SoftKeyboardInset::hidden());

        set_soft_keyboard_inset(SoftKeyboardInset::new(320, 250));
        let current = soft_keyboard_inset();
        assert!(current.visible);
        assert_eq!(current.height, 320);
        assert_eq!(current.animation_duration_ms, 250);

        let safe = crate::view::EdgeInsets {
            top: 44,
            right: 0,
            bottom: 34,
            left: 0,
        };
        let combined = current.apply_to_viewport_insets(safe);
        assert_eq!(combined.top, 44);
        assert_eq!(combined.bottom, 320);

        // When keyboard is hidden, safe area bottom is preserved.
        clear_soft_keyboard_inset();
        assert_eq!(
            soft_keyboard_inset().apply_to_viewport_insets(safe).bottom,
            34
        );
    }

    #[test]
    fn android_and_ios_keyboard_inset_conversions() {
        // Android xxhdpi (480 dpi = 3.0x): 960px -> 320dp
        assert_eq!(android_ime_inset_from_pixels(960, Some(480)), 320);
        assert_eq!(android_ime_inset_from_pixels(300, None), 300);
        assert_eq!(android_ime_inset_from_pixels(300, Some(0)), 300);
        assert_eq!(android_ime_inset_from_pixels(-50, Some(480)), 0);
        assert_eq!(android_ime_inset_from_pixels(0, Some(480)), 0);

        // iOS docked keyboard: window 844pt, keyboard y=508, h=336 -> 336pt overlap
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 508.0, 336.0), 336);
        // Floating keyboard detached from bottom edge -> 0 bottom occlusion
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 350.0, 260.0), 0);
        // Dismissed keyboard off-screen below window -> 0
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 844.0, 336.0), 0);
        // Partially animating in -> partial overlap
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 700.0, 336.0), 144);
        // Non-finite or degenerate inputs fail closed to 0
        assert_eq!(ios_keyboard_inset_from_frame(f64::NAN, 500.0, 300.0), 0);
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 500.0, 0.0), 0);
        assert_eq!(ios_keyboard_inset_from_frame(0.0, 0.0, 300.0), 0);

        let hidden = SoftKeyboardInset::new(0, 120);
        let shown = SoftKeyboardInset::new(320, 250);
        assert!(!hidden.is_visible());
        assert!(shown.is_visible());
        assert_eq!(shown.height_delta(hidden), 320);
        assert_eq!(hidden.height_delta(shown), -320);
    }
}
