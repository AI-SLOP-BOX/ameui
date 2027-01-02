//! OS-level non-activating floating window style (`NSPanel` / `WS_EX_NOACTIVATE`).
//!
//! `winit`'s `with_active(false)` only prevents activation when the window is
//! first mapped; clicking the window still activates the application on macOS
//! and Windows. Applying the native non-activating style keeps resident HUDs,
//! launch bars, and overlay palettes from stealing focus from the target app.

#[cfg(target_os = "macos")]
pub(crate) fn apply_nonactivating_window_style(
    window: &winit::window::Window,
) -> Result<(), String> {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_app_kit::NSView;
    use objc2_foundation::MainThreadMarker;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL: usize = 1 << 7;
    const NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES: usize = 1 << 0;
    const NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY: usize = 1 << 8;

    if MainThreadMarker::new().is_none() {
        return Err("nonactivating window style must be applied on the main thread".to_string());
    }
    let handle = window
        .window_handle()
        .map_err(|error| format!("failed to read window handle: {error}"))?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return Ok(());
    };
    let ns_view_ptr = appkit.ns_view.as_ptr();
    // SAFETY: `ns_view_ptr` is the raw NSView pointer from a live winit window handle, read on the main thread while the window is alive.
    unsafe {
        let ns_view = &*(ns_view_ptr as *const NSView);
        let Some(ns_window) = ns_view.window() else {
            return Ok(());
        };
        let ns_win_obj: &AnyObject = &*(&*ns_window as *const _ as *const AnyObject);
        let style_mask: usize = msg_send![ns_win_obj, styleMask];
        let _: () = msg_send![
            ns_win_obj,
            setStyleMask: style_mask | NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL
        ];
        let _: () = msg_send![ns_win_obj, setHidesOnDeactivate: false];
        let behavior: usize = msg_send![ns_win_obj, collectionBehavior];
        let _: () = msg_send![
            ns_win_obj,
            setCollectionBehavior: behavior
                | NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES
                | NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY
        ];
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn apply_nonactivating_window_style(
    window: &winit::window::Window,
) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const GWL_EXSTYLE: i32 = -20;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(hwnd: *mut std::ffi::c_void, n_index: i32) -> isize;
        fn SetWindowLongPtrW(
            hwnd: *mut std::ffi::c_void,
            n_index: i32,
            dw_new_long: isize,
        ) -> isize;
        fn SetWindowPos(
            hwnd: *mut std::ffi::c_void,
            hwnd_insert_after: *mut std::ffi::c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
    }

    let handle = window
        .window_handle()
        .map_err(|error| format!("failed to read window handle: {error}"))?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return Ok(());
    };
    let hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
    // SAFETY: `hwnd` is the live Win32 window handle from the window's own `RawWindowHandle` and stays valid while the window exists.
    unsafe {
        SetLastError(0);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if win32_style_update_failed(ex_style, GetLastError()) {
            return Err("GetWindowLongPtrW failed when applying nonactivating style".to_string());
        }
        let next_style = win32_nonactivating_ex_style(ex_style);
        SetLastError(0);
        let previous_style = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style);
        if win32_style_update_failed(previous_style, GetLastError()) {
            return Err("SetWindowLongPtrW failed when applying nonactivating style".to_string());
        }
        let positioned = SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        if win32_window_pos_failed(positioned) {
            return Err("SetWindowPos failed when applying nonactivating style".to_string());
        }
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
const WS_EX_NOACTIVATE: isize = 0x0800_0000;
#[cfg(any(target_os = "windows", test))]
const WS_EX_TOOLWINDOW: isize = 0x0000_0080;

#[cfg(any(target_os = "windows", test))]
fn win32_nonactivating_ex_style(current: isize) -> isize {
    current | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
}

#[cfg(any(target_os = "windows", test))]
fn win32_style_update_failed(previous: isize, last_error: u32) -> bool {
    previous == 0 && last_error != 0
}

#[cfg(any(target_os = "windows", test))]
fn win32_window_pos_failed(result: i32) -> bool {
    result == 0
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn apply_nonactivating_window_style(
    _window: &winit::window::Window,
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_nonactivating_style_preserves_existing_bits() {
        let styled = win32_nonactivating_ex_style(0x0000_0020);
        assert_eq!(styled & 0x0000_0020, 0x0000_0020);
        assert_eq!(styled & WS_EX_NOACTIVATE, WS_EX_NOACTIVATE);
        assert_eq!(styled & WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW);
        assert_eq!(win32_nonactivating_ex_style(styled), styled);
    }

    #[test]
    fn win32_style_and_window_pos_failure_detection() {
        assert!(!win32_style_update_failed(0, 0));
        assert!(win32_style_update_failed(0, 5));
        assert!(!win32_style_update_failed(0x10, 0));

        assert!(win32_window_pos_failed(0));
        assert!(!win32_window_pos_failed(1));
    }
}
