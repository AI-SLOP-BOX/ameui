use std::ffi::c_void;
use std::ptr::null_mut;

use super::{BridgeError, ResidentSystemBackend, ScreenRect, SystemSettingsPane};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GuiThreadInfo {
    cb_size: u32,
    flags: u32,
    hwnd_active: *mut c_void,
    hwnd_focus: *mut c_void,
    hwnd_capture: *mut c_void,
    hwnd_menu_owner: *mut c_void,
    hwnd_move_size: *mut c_void,
    hwnd_caret: *mut c_void,
    rc_caret: Rect,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeybdInput {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union InputUnion {
    ki: KeybdInput,
    _padding: [u8; 28],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    r#type: u32,
    u: InputUnion,
}

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_CONTROL: u16 = 0x11;
const VK_V: u16 = 0x56;
const SW_SHOWNORMAL: i32 = 1;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(lp_point: *mut Point) -> i32;
    fn GetGUIThreadInfo(id_thread: u32, pgui: *mut GuiThreadInfo) -> i32;
    fn ClientToScreen(hwnd: *mut c_void, lp_point: *mut Point) -> i32;
    fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> isize;
}

/// Windows native resident backend using Win32 `user32` / `shell32` APIs.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsResidentBackend;

impl WindowsResidentBackend {
    fn settings_uri(pane: &SystemSettingsPane) -> String {
        match pane {
            SystemSettingsPane::ScreenCapture => "ms-settings:privacy-broadfilesystemaccess".to_owned(),
            SystemSettingsPane::Accessibility => "ms-settings:easeofaccess".to_owned(),
            SystemSettingsPane::Microphone => "ms-settings:privacy-microphone".to_owned(),
            SystemSettingsPane::Camera => "ms-settings:privacy-webcam".to_owned(),
            SystemSettingsPane::Privacy => "ms-settings:privacy".to_owned(),
            SystemSettingsPane::Custom(uri) => uri.clone(),
        }
    }
}

impl ResidentSystemBackend for WindowsResidentBackend {
    fn system_caret_rect(&self) -> Result<Option<ScreenRect>, BridgeError> {
        unsafe {
            let mut info: GuiThreadInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<GuiThreadInfo>() as u32;
            if GetGUIThreadInfo(0, &mut info) == 0 || info.hwnd_caret.is_null() {
                return Ok(None);
            }
            let mut top_left = Point {
                x: info.rc_caret.left,
                y: info.rc_caret.top,
            };
            let mut bottom_right = Point {
                x: info.rc_caret.right,
                y: info.rc_caret.bottom,
            };
            if ClientToScreen(info.hwnd_caret, &mut top_left) == 0
                || ClientToScreen(info.hwnd_caret, &mut bottom_right) == 0
            {
                return Ok(None);
            }
            let w = (bottom_right.x - top_left.x).max(1);
            let h = (bottom_right.y - top_left.y).max(1);
            Ok(Some(ScreenRect::new(
                f64::from(top_left.x),
                f64::from(top_left.y),
                f64::from(w),
                f64::from(h),
            )))
        }
    }

    fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
        unsafe {
            let mut pt = Point::default();
            if GetCursorPos(&mut pt) == 0 {
                return Err(BridgeError::Failed("GetCursorPos failed".to_owned()));
            }
            Ok((f64::from(pt.x), f64::from(pt.y)))
        }
    }

    fn paste_to_previous_app(&self) -> Result<(), BridgeError> {
        let key_event = |vk: u16, flags: u32| Input {
            r#type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk: vk,
                    w_scan: 0,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        };
        let inputs = [
            key_event(VK_CONTROL, 0),
            key_event(VK_V, 0),
            key_event(VK_V, KEYEVENTF_KEYUP),
            key_event(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        unsafe {
            let sent = SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            );
            if sent != inputs.len() as u32 {
                return Err(BridgeError::Failed(format!(
                    "SendInput sent {sent} of {} events",
                    inputs.len()
                )));
            }
        }
        Ok(())
    }

    fn open_system_settings_pane(&self, pane: SystemSettingsPane) -> Result<(), BridgeError> {
        let uri = Self::settings_uri(&pane);
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let res = ShellExecuteW(
                null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
            if res <= 32 {
                return Err(BridgeError::Failed(format!(
                    "ShellExecuteW failed with code {res} for `{uri}`"
                )));
            }
        }
        Ok(())
    }
}
