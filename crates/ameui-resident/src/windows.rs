use std::ffi::c_void;
use std::ptr::null_mut;

use super::{
    BridgeError, CapturedDisplay, ResidentSystemBackend, ScreenRect, SystemSettingsPane,
    TrackedWindow, windows_settings_uri,
};
use crate::com_slots;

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

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_CONTROL: u16 = 0x11;
const VK_V: u16 = 0x56;
const SW_SHOWNORMAL: i32 = 1;

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const CLSCTX_INPROC_SERVER: u32 = 0x1;
const UIA_TEXT_PATTERN2_ID: i32 = 10024;
const S_OK: i32 = 0;
const S_FALSE: i32 = 1;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SRCCOPY: u32 = 0x00CC_0020;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

// CLSID_CUIAutomation: {ff48dba4-60ef-4201-aa87-54103eef594e}
const CLSID_CUI_AUTOMATION: Guid = Guid {
    data1: 0xff48_dba4,
    data2: 0x60ef,
    data3: 0x4201,
    data4: [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e],
};

// IID_IUIAutomation: {30cbe57d-d9d0-452a-ab13-7ac5ac4825ee}
const IID_IUI_AUTOMATION: Guid = Guid {
    data1: 0x30cb_e57d,
    data2: 0xd9d0,
    data3: 0x452a,
    data4: [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee],
};

// IID_IUIAutomationTextPattern2: {506a921a-fcc9-409f-b23b-37eb74106872}
const IID_IUI_AUTOMATION_TEXT_PATTERN2: Guid = Guid {
    data1: 0x506a_921a,
    data2: 0xfcc9,
    data3: 0x409f,
    data4: [0xb2, 0x3b, 0x37, 0xeb, 0x74, 0x10, 0x68, 0x72],
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(lp_point: *mut Point) -> i32;
    fn GetGUIThreadInfo(id_thread: u32, pgui: *mut GuiThreadInfo) -> i32;
    fn ClientToScreen(hwnd: *mut c_void, lp_point: *mut Point) -> i32;
    fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetDC(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
    fn EnumWindows(
        lp_enum_func: unsafe extern "system" fn(*mut c_void, isize) -> i32,
        l_param: isize,
    ) -> i32;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn GetWindowTextW(hwnd: *mut c_void, lp_string: *mut u16, n_max_count: i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
    fn GetWindowRect(hwnd: *mut c_void, lp_rect: *mut Rect) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateCompatibleBitmap(hdc: *mut c_void, cx: i32, cy: i32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
    fn DeleteObject(ho: *mut c_void) -> i32;
    fn BitBlt(
        hdc: *mut c_void,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdc_src: *mut c_void,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        hdc: *mut c_void,
        hbm: *mut c_void,
        start: u32,
        c_lines: u32,
        lpv_bits: *mut c_void,
        lpbmi: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SafeArrayGetLBound(psa: *mut c_void, n_dim: u32, pl_lbound: *mut i32) -> i32;
    fn SafeArrayGetUBound(psa: *mut c_void, n_dim: u32, pl_ubound: *mut i32) -> i32;
    fn SafeArrayGetVartype(psa: *mut c_void, pvt: *mut u16) -> i32;
    fn SafeArrayAccessData(psa: *mut c_void, ppv_data: *mut *mut c_void) -> i32;
    fn SafeArrayUnaccessData(psa: *mut c_void) -> i32;
    fn SafeArrayDestroy(psa: *mut c_void) -> i32;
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

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    unsafe fn init_apartment() -> Result<Self, i32> {
        // SAFETY: COM is initialized on the current thread; the returned guard pairs it with a matching `CoUninitialize`.
        let hr = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == -2147417850 {
            // RPC_E_CHANGED_MODE: COM already initialized on this thread with another model.
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(hr)
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: this guard is only created after a successful `CoInitializeEx` on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

#[inline]
unsafe fn com_vtable(obj: *mut c_void) -> *const *const c_void {
    // SAFETY: `obj` is a live COM interface pointer whose first field is the vtable pointer.
    unsafe { *(obj as *const *const *const c_void) }
}

unsafe fn com_release(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    // SAFETY: `obj` is a live COM interface pointer and the vtable slot is transmuted to the matching `IUnknown::Release` signature.
    unsafe {
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*com_vtable(obj).add(com_slots::IUNKNOWN_RELEASE));
        release(obj);
    }
}

unsafe fn com_query_interface(obj: *mut c_void, iid: &Guid) -> Option<*mut c_void> {
    if obj.is_null() {
        return None;
    }
    let mut out: *mut c_void = null_mut();
    // SAFETY: `obj` is a live COM interface pointer and the vtable slot is transmuted to the matching `QueryInterface` signature.
    let hr = unsafe {
        let qi: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
            std::mem::transmute(*com_vtable(obj).add(com_slots::IUNKNOWN_QUERY_INTERFACE));
        qi(obj, iid, &mut out)
    };
    if hr >= 0 && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

/// UI Automation fallback for Chromium/Electron/VSCode/WinUI apps where
/// `GetGUIThreadInfo` does not report a Win32 caret HWND.
unsafe fn uia_caret_rect() -> Option<ScreenRect> {
    // SAFETY: initializes COM on this thread for the duration of the UI Automation query.
    let _com = unsafe { ComGuard::init_apartment().ok()? };

    let mut uia: *mut c_void = null_mut();
    // SAFETY: `CoCreateInstance` returns a valid +1 COM interface or an error HRESULT, checked below.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_CUI_AUTOMATION,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IUI_AUTOMATION,
            &mut uia,
        )
    };
    if hr < 0 || uia.is_null() {
        return None;
    }

    let mut focused: *mut c_void = null_mut();
    // SAFETY: `uia` is a live COM interface pointer and the vtable slot matches `IUIAutomation::GetFocusedElement`.
    let hr_focus = unsafe {
        let get_focused: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*com_vtable(uia).add(com_slots::IUIAUTOMATION_GET_FOCUSED_ELEMENT));
        get_focused(uia, &mut focused)
    };
    // SAFETY: `uia` is a non-null +1 COM interface pointer released exactly once here.
    unsafe { com_release(uia) };
    if hr_focus < 0 || focused.is_null() {
        return None;
    }

    let mut pattern_unk: *mut c_void = null_mut();
    // SAFETY: `focused` is a live COM element pointer and the vtable slot matches `GetCurrentPattern`.
    let hr_pat = unsafe {
        let get_pattern: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32 =
            std::mem::transmute(
                *com_vtable(focused).add(com_slots::IUIAUTOMATION_ELEMENT_GET_CURRENT_PATTERN),
            );
        get_pattern(focused, UIA_TEXT_PATTERN2_ID, &mut pattern_unk)
    };
    // SAFETY: `focused` is a non-null +1 COM element pointer released exactly once here.
    unsafe { com_release(focused) };
    if hr_pat < 0 || pattern_unk.is_null() {
        return None;
    }

    // SAFETY: `pattern_unk` is a live COM interface pointer and the IID is a valid static GUID.
    let text_pat2 = unsafe { com_query_interface(pattern_unk, &IID_IUI_AUTOMATION_TEXT_PATTERN2) };
    // SAFETY: `pattern_unk` is a non-null +1 COM interface pointer released exactly once here.
    unsafe { com_release(pattern_unk) };
    let text_pat2 = text_pat2?;

    let mut is_active: i32 = 0;
    let mut range: *mut c_void = null_mut();
    // SAFETY: `text_pat2` is a live COM interface pointer and the vtable slot matches `GetCaretRange`.
    let hr_caret = unsafe {
        let get_caret_range: unsafe extern "system" fn(
            *mut c_void,
            *mut i32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(
            *com_vtable(text_pat2).add(com_slots::IUIAUTOMATION_TEXT_PATTERN2_GET_CARET_RANGE),
        );
        get_caret_range(text_pat2, &mut is_active, &mut range)
    };
    // SAFETY: `text_pat2` is a non-null +1 COM interface pointer released exactly once here.
    unsafe { com_release(text_pat2) };
    if hr_caret < 0 || range.is_null() {
        return None;
    }

    let mut rects_sa: *mut c_void = null_mut();
    // SAFETY: `range` is a live COM interface pointer and the vtable slot matches `GetBoundingRectangles`.
    let hr_rects = unsafe {
        let get_rects: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(
                *com_vtable(range).add(com_slots::IUIAUTOMATION_TEXT_RANGE_GET_BOUNDING_RECTANGLES),
            );
        get_rects(range, &mut rects_sa)
    };
    // SAFETY: `range` is a non-null +1 COM interface pointer released exactly once here.
    unsafe { com_release(range) };
    if hr_rects < 0 || rects_sa.is_null() {
        return None;
    }

    let mut lbound = 0i32;
    let mut ubound = -1i32;
    let mut vartype = 0u16;
    let mut result = None;
    // SAFETY: `rects_sa` is a live COM SAFEARRAY, bounds and vartype are validated before `SafeArrayAccessData` and paired with `SafeArrayUnaccessData`.
    unsafe {
        if SafeArrayGetLBound(rects_sa, 1, &mut lbound) >= 0
            && SafeArrayGetUBound(rects_sa, 1, &mut ubound) >= 0
            && SafeArrayGetVartype(rects_sa, &mut vartype) >= 0
            && vartype == 5 /* VT_R8 */
            && i64::from(ubound) - i64::from(lbound) + 1 >= 4
        {
            let mut raw: *mut c_void = null_mut();
            if SafeArrayAccessData(rects_sa, &mut raw) >= 0 && !raw.is_null() {
                let coords = std::slice::from_raw_parts(raw as *const f64, 4);
                if coords.iter().all(|v| v.is_finite()) {
                    let w = coords[2].max(1.0);
                    let h = coords[3].max(1.0);
                    result = Some(ScreenRect::new(coords[0], coords[1], w, h));
                }
                let _ = SafeArrayUnaccessData(rects_sa);
            }
        }
        let _ = SafeArrayDestroy(rects_sa);
    }
    result
}

/// Windows native resident backend using Win32 `user32` / `gdi32` / `shell32`
/// and COM UI Automation (`IUIAutomationTextPattern2`) APIs.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsResidentBackend;

impl WindowsResidentBackend {
    fn settings_uri(pane: &SystemSettingsPane) -> Result<String, BridgeError> {
        windows_settings_uri(pane)
    }
}

impl ResidentSystemBackend for WindowsResidentBackend {
    fn system_caret_rect(&self) -> Result<Option<ScreenRect>, BridgeError> {
        // SAFETY: `GetGUIThreadInfo` writes to a zeroed struct with `cb_size` set and the reported caret handle is null-checked.
        unsafe {
            let mut info: GuiThreadInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<GuiThreadInfo>() as u32;
            if GetGUIThreadInfo(0, &mut info) != 0 && !info.hwnd_caret.is_null() {
                let mut top_left = Point {
                    x: info.rc_caret.left,
                    y: info.rc_caret.top,
                };
                let mut bottom_right = Point {
                    x: info.rc_caret.right,
                    y: info.rc_caret.bottom,
                };
                if ClientToScreen(info.hwnd_caret, &mut top_left) != 0
                    && ClientToScreen(info.hwnd_caret, &mut bottom_right) != 0
                {
                    let w = (i64::from(bottom_right.x) - i64::from(top_left.x)).max(1);
                    let h = (i64::from(bottom_right.y) - i64::from(top_left.y)).max(1);
                    return Ok(Some(ScreenRect::new(
                        f64::from(top_left.x),
                        f64::from(top_left.y),
                        w as f64,
                        h as f64,
                    )));
                }
            }
            Ok(uia_caret_rect())
        }
    }

    fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
        // SAFETY: `GetCursorPos` writes into a valid stack POINT and its failure is checked.
        unsafe {
            let mut pt = Point::default();
            if GetCursorPos(&mut pt) == 0 {
                return Err(BridgeError::Failed("GetCursorPos failed".to_owned()));
            }
            Ok((f64::from(pt.x), f64::from(pt.y)))
        }
    }

    fn capture_display(&self, _display_id: Option<u32>) -> Result<CapturedDisplay, BridgeError> {
        // SAFETY: `GetSystemMetrics` takes no pointers and the returned dimensions are checked positive.
        unsafe {
            let width = GetSystemMetrics(SM_CXSCREEN);
            let height = GetSystemMetrics(SM_CYSCREEN);
            if width <= 0 || height <= 0 {
                return Err(BridgeError::Failed(
                    "GetSystemMetrics returned non-positive screen size".to_owned(),
                ));
            }
            let pixel_bytes = usize::try_from(width)
                .ok()
                .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
                .and_then(|pixels| pixels.checked_mul(4))
                .ok_or_else(|| {
                    BridgeError::Failed("screen capture dimensions overflow".to_owned())
                })?;
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return Err(BridgeError::Failed("GetDC(NULL) failed".to_owned()));
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return Err(BridgeError::Failed("CreateCompatibleDC failed".to_owned()));
            }
            let bmp = CreateCompatibleBitmap(screen_dc, width, height);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return Err(BridgeError::Failed(
                    "CreateCompatibleBitmap failed".to_owned(),
                ));
            }
            let old_obj = SelectObject(mem_dc, bmp);
            let blt_ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, 0, 0, SRCCOPY);
            // GetDIBits requires the source bitmap not be selected into any DC.
            SelectObject(mem_dc, old_obj);
            let mut rgba_bytes = vec![0u8; pixel_bytes];
            let mut bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: width,
                    bi_height: -height, // top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    ..Default::default()
                },
                bmi_colors: [0],
            };
            let lines = if blt_ok != 0 {
                GetDIBits(
                    mem_dc,
                    bmp,
                    0,
                    height as u32,
                    rgba_bytes.as_mut_ptr().cast::<c_void>(),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);

            if blt_ok == 0 || lines as i32 != height {
                return Err(BridgeError::Failed(format!(
                    "BitBlt/GetDIBits failed (copied {lines} of {height} lines)"
                )));
            }
            let dpi = GetDpiForSystem();
            let scale_factor = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
            for px in rgba_bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2); // BGRA -> RGBA
                px[3] = 255;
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
        // SAFETY: `SendInput` reads a valid slice of INPUT structs with the matching struct size.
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
        let uri = Self::settings_uri(&pane)?;
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `ShellExecuteW` receives NUL-terminated wide-string buffers that stay alive for the synchronous call.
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

    fn find_window(&self, app_id_or_title: &str) -> Result<Option<TrackedWindow>, BridgeError> {
        struct SearchState {
            needle_lower: String,
            found: Option<TrackedWindow>,
        }

        unsafe extern "system" fn enum_proc(hwnd: *mut c_void, l_param: isize) -> i32 {
            // SAFETY: `l_param` is the `*mut SearchState` pointer passed to `EnumWindows` and is valid for the synchronous enumeration.
            let state = unsafe { &mut *(l_param as *mut SearchState) };
            // SAFETY: `hwnd` is a live window handle supplied by `EnumWindows`.
            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return 1;
            }
            let mut buf = [0u16; 512];
            // SAFETY: `hwnd` is live and the fixed 512-unit buffer is valid for the requested length.
            let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if len <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if !title.to_lowercase().contains(&state.needle_lower) {
                return 1;
            }
            let mut rect = Rect::default();
            // SAFETY: `hwnd` is live and `rect` is a valid out-pointer.
            if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
                return 1;
            }
            let mut pid = 0u32;
            // SAFETY: `hwnd` is live and `pid` is a valid out-pointer.
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            let width = (i64::from(rect.right) - i64::from(rect.left)).max(0);
            let height = (i64::from(rect.bottom) - i64::from(rect.top)).max(0);
            state.found = Some(TrackedWindow {
                title,
                app_id: String::new(),
                pid,
                bounds: ScreenRect::new(
                    f64::from(rect.left),
                    f64::from(rect.top),
                    width as f64,
                    height as f64,
                ),
            });
            0
        }

        let needle_lower = app_id_or_title.trim().to_lowercase();
        if needle_lower.is_empty() {
            return Ok(None);
        }
        let mut state = SearchState {
            needle_lower,
            found: None,
        };
        // SAFETY: `state` stays alive on the stack for the synchronous `EnumWindows` callback.
        unsafe {
            EnumWindows(enum_proc, (&mut state as *mut SearchState) as isize);
        }
        Ok(state.found)
    }
}
