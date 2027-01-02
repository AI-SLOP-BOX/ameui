use std::ffi::{CStr, c_void};
use std::ptr::null_mut;

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use super::{
    BridgeError, CapturedDisplay, ResidentSystemBackend, ScreenRect, SystemSettingsPane,
    validate_custom_settings_uri,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    fn CGEventCreateKeyboardEvent(
        source: *const c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGMainDisplayID() -> u32;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayCreateImage(display: u32) -> *mut c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGImageGetBytesPerRow(image: *const c_void) -> usize;
    fn CGImageGetDataProvider(image: *const c_void) -> *const c_void;
    fn CGDataProviderCopyData(provider: *const c_void) -> *const c_void;
    fn CGImageRelease(image: *mut c_void);
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        c_str: *const i8,
        encoding: u32,
    ) -> *const c_void;
    fn CFDataGetBytePtr(the_data: *const c_void) -> *const u8;
    fn CFDataGetLength(the_data: *const c_void) -> isize;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *mut c_void,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: *const c_void,
        parameterized_attribute: *const c_void,
        parameter: *const c_void,
        result: *mut *mut c_void,
    ) -> i32;
    fn AXValueGetValue(value: *const c_void, value_type: i32, value_ptr: *mut c_void) -> bool;
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const K_AX_VALUE_CGRECT_TYPE: i32 = 3;
const K_VK_ANSI_V: u16 = 0x09;

struct CFType(*const c_void);

impl CFType {
    fn new(ptr: *const c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    const fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for CFType {
    fn drop(&mut self) {
        // SAFETY: `CFType` only wraps non-null CF pointers returned with +1 ownership and releases each once in `Drop`.
        unsafe { CFRelease(self.0) };
    }
}

struct CGImage(*mut c_void);

impl Drop for CGImage {
    fn drop(&mut self) {
        // SAFETY: `CGImage` only wraps non-null `CGImageRef` values created with +1 ownership and releases each once in `Drop`.
        unsafe { CGImageRelease(self.0) };
    }
}

fn cf_str(c_str: &CStr) -> Option<CFType> {
    let ptr =
        // SAFETY: `c_str` is a valid NUL-terminated C string and `CFStringCreateWithCString` returns a +1 CFString or null, checked by `CFType::new`.
        unsafe { CFStringCreateWithCString(null_mut(), c_str.as_ptr(), K_CF_STRING_ENCODING_UTF8) };
    CFType::new(ptr)
}

/// macOS native resident backend using CoreGraphics, ApplicationServices AX, and NSWorkspace.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacOsResidentBackend;

impl MacOsResidentBackend {
    /// Returns whether the current process is trusted for macOS Accessibility APIs.
    #[must_use]
    pub fn has_accessibility_permission() -> bool {
        // SAFETY: `AXIsProcessTrusted` takes no arguments and only reads process trust state.
        unsafe { AXIsProcessTrusted() }
    }

    fn settings_url(pane: &SystemSettingsPane) -> Result<String, BridgeError> {
        let url = match pane {
            SystemSettingsPane::ScreenCapture => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
                    .to_owned()
            }
            SystemSettingsPane::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
                    .to_owned()
            }
            SystemSettingsPane::Microphone => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
                    .to_owned()
            }
            SystemSettingsPane::Camera => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera".to_owned()
            }
            SystemSettingsPane::Privacy => {
                "x-apple.systempreferences:com.apple.preference.security".to_owned()
            }
            SystemSettingsPane::Custom(uri) => {
                validate_custom_settings_uri(uri, "x-apple.systempreferences")?;
                uri.clone()
            }
        };
        Ok(url)
    }
}

impl ResidentSystemBackend for MacOsResidentBackend {
    fn system_caret_rect(&self) -> Result<Option<ScreenRect>, BridgeError> {
        // SAFETY: accessibility calls receive live CoreFoundation objects wrapped in `CFType` for ownership and raw pointers are null-checked before use.
        unsafe {
            let Some(sys) = CFType::new(AXUIElementCreateSystemWide()) else {
                return Ok(None);
            };
            let Some(attr_focused) = cf_str(c"AXFocusedUIElement") else {
                return Ok(None);
            };
            let mut focused: *mut c_void = null_mut();
            let err =
                AXUIElementCopyAttributeValue(sys.as_ptr(), attr_focused.as_ptr(), &mut focused);
            if err != 0 {
                return Ok(None);
            }
            let Some(focused) = CFType::new(focused) else {
                return Ok(None);
            };

            let Some(attr_range) = cf_str(c"AXSelectedTextRange") else {
                return Ok(None);
            };
            let mut range_val: *mut c_void = null_mut();
            let err = AXUIElementCopyAttributeValue(
                focused.as_ptr(),
                attr_range.as_ptr(),
                &mut range_val,
            );
            if err != 0 {
                return Ok(None);
            }
            let Some(range_val) = CFType::new(range_val) else {
                return Ok(None);
            };

            let Some(attr_bounds) = cf_str(c"AXBoundsForRange") else {
                return Ok(None);
            };
            let mut bounds_val: *mut c_void = null_mut();
            let err = AXUIElementCopyParameterizedAttributeValue(
                focused.as_ptr(),
                attr_bounds.as_ptr(),
                range_val.as_ptr(),
                &mut bounds_val,
            );
            if err != 0 {
                return Ok(None);
            }
            let Some(bounds_val) = CFType::new(bounds_val) else {
                return Ok(None);
            };

            let mut rect = CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: 0.0,
                    height: 0.0,
                },
            };
            let ok = AXValueGetValue(
                bounds_val.as_ptr(),
                K_AX_VALUE_CGRECT_TYPE,
                (&mut rect as *mut CGRect).cast::<c_void>(),
            );
            if !ok {
                return Ok(None);
            }
            Ok(Some(ScreenRect::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            )))
        }
    }

    fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
        // SAFETY: `CGEventCreate` returns a +1 CGEvent or null (checked by `CFType::new`) and `CGEventGetLocation` accepts that live event.
        unsafe {
            let Some(event) = CFType::new(CGEventCreate(null_mut())) else {
                return Err(BridgeError::Failed(
                    "CGEventCreate returned null".to_owned(),
                ));
            };
            let loc = CGEventGetLocation(event.as_ptr());
            Ok((loc.x, loc.y))
        }
    }

    fn capture_display(&self, display_id: Option<u32>) -> Result<CapturedDisplay, BridgeError> {
        // SAFETY: `CGDisplayCreateImage` returns a +1 CGImage or null (checked) and the image is wrapped in `CGImage` for balanced release.
        unsafe {
            let did = display_id.unwrap_or_else(|| CGMainDisplayID());
            let image_ptr = CGDisplayCreateImage(did);
            if image_ptr.is_null() {
                return Err(BridgeError::PermissionDenied(
                    "CGDisplayCreateImage returned null (Screen Recording permission may be required)".to_owned(),
                ));
            }
            let image = CGImage(image_ptr);
            let width = CGImageGetWidth(image.0);
            let height = CGImageGetHeight(image.0);
            let bytes_per_row = CGImageGetBytesPerRow(image.0);
            let logical_wide = CGDisplayPixelsWide(did).max(1);
            let scale_factor = (width as f64 / logical_wide as f64).max(1.0);
            let provider = CGImageGetDataProvider(image.0);
            if provider.is_null() {
                return Err(BridgeError::Failed(
                    "CGImageGetDataProvider returned null".to_owned(),
                ));
            }
            let Some(data) = CFType::new(CGDataProviderCopyData(provider)) else {
                return Err(BridgeError::Failed(
                    "CGDataProviderCopyData returned null".to_owned(),
                ));
            };
            let ptr = CFDataGetBytePtr(data.as_ptr());
            let len = CFDataGetLength(data.as_ptr()).max(0) as usize;
            if ptr.is_null() || len == 0 {
                return Err(BridgeError::Failed(
                    "CFDataGetBytePtr returned null or empty image data".to_owned(),
                ));
            }
            let raw = std::slice::from_raw_parts(ptr, len);
            let row_bytes = width
                .checked_mul(4)
                .ok_or_else(|| BridgeError::Failed("display row byte size overflow".to_owned()))?;
            if width == 0 || height == 0 || bytes_per_row < row_bytes {
                return Err(BridgeError::Failed(
                    "invalid display image geometry".to_owned(),
                ));
            }
            let required_len = height
                .checked_mul(bytes_per_row)
                .ok_or_else(|| BridgeError::Failed("display image size overflow".to_owned()))?;
            if raw.len() < required_len {
                return Err(BridgeError::Failed(format!(
                    "CFData length {} is smaller than required image size {required_len}",
                    raw.len()
                )));
            }
            let capacity = width
                .checked_mul(height)
                .and_then(|pixels| pixels.checked_mul(4))
                .ok_or_else(|| BridgeError::Failed("RGBA buffer size overflow".to_owned()))?;
            let mut rgba_bytes = Vec::with_capacity(capacity);
            for y in 0..height {
                let row_start = y * bytes_per_row;
                for x in 0..width {
                    let idx = row_start + x * 4;
                    // CGDisplayCreateImage returns BGRA8
                    rgba_bytes.push(raw[idx + 2]);
                    rgba_bytes.push(raw[idx + 1]);
                    rgba_bytes.push(raw[idx]);
                    rgba_bytes.push(raw[idx + 3]);
                }
            }
            if rgba_bytes.len() != capacity {
                return Err(BridgeError::Failed(format!(
                    "RGBA buffer length {} does not match expected {capacity}",
                    rgba_bytes.len()
                )));
            }
            Ok(CapturedDisplay {
                width: width as u32,
                height: height as u32,
                scale_factor,
                rgba_bytes,
            })
        }
    }

    fn paste_to_previous_app(&self) -> Result<(), BridgeError> {
        // SAFETY: keyboard events are created with +1 ownership, null-checked via `CFType::new`, and posted with valid event pointers.
        unsafe {
            let Some(down) = CFType::new(CGEventCreateKeyboardEvent(null_mut(), K_VK_ANSI_V, true))
            else {
                return Err(BridgeError::Failed(
                    "CGEventCreateKeyboardEvent returned null".to_owned(),
                ));
            };
            let Some(up) = CFType::new(CGEventCreateKeyboardEvent(null_mut(), K_VK_ANSI_V, false))
            else {
                return Err(BridgeError::Failed(
                    "CGEventCreateKeyboardEvent returned null".to_owned(),
                ));
            };
            CGEventSetFlags(down.as_ptr().cast_mut(), K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventSetFlags(up.as_ptr().cast_mut(), K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventPost(K_CG_HID_EVENT_TAP, down.as_ptr().cast_mut());
            CGEventPost(K_CG_HID_EVENT_TAP, up.as_ptr().cast_mut());
            Ok(())
        }
    }

    fn open_system_settings_pane(&self, pane: SystemSettingsPane) -> Result<(), BridgeError> {
        let url_string = Self::settings_url(&pane)?;
        // SAFETY: `NSWorkspace` and `NSURL` are accessed from a live autoreleased Objective-C object graph on the current thread.
        unsafe {
            let ns_str = NSString::from_str(&url_string);
            let Some(url) = NSURL::URLWithString(&ns_str) else {
                return Err(BridgeError::Failed(format!(
                    "invalid system settings URL `{url_string}`"
                )));
            };
            let ws = NSWorkspace::sharedWorkspace();
            if !ws.openURL(&url) {
                return Err(BridgeError::Failed(format!(
                    "NSWorkspace failed to open `{url_string}`"
                )));
            }
        }
        Ok(())
    }
}
