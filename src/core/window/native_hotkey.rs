//! OS-global hotkey sink, used to summon a panel from any application.
//!
//! * **macOS:** an AppKit *global* event monitor for `KeyDown` events turns a
//!   matching chord into a [`RuntimeEvent::GlobalHotkey`] delivered through
//!   winit's proxy. Default preset: Option+Space.
//! * **Linux/X11:** a dedicated `x11rb` connection grabs the chosen chord on
//!   the root window with `XGrabKey` (owner_events = false, exclusive) and a
//!   worker thread forwards matching `KeyPress` events through the same proxy.
//!   Default preset: **Ctrl+Space** — on Linux Option is Alt, and Alt+Space is
//!   commonly owned by window managers, so Control is the safer modifier.
//!
//! The chord representation, id encoding and matcher are pure and shared by
//! both paths. They are public so hosts and measurement pins can exercise the
//! logic without a live display server.
//!
//! Caveats, all deliberate:
//! * macOS needs Accessibility (Input Monitoring) permission for a global
//!   monitor to receive other applications' key events.
//! * AppKit global-monitor blocks return `()`; unlike the stylus *local*
//!   monitor a matched chord cannot be consumed, so "consuming" just means it
//!   is not forwarded elsewhere.
//! * X11 grabs are exclusive. If a window manager or another app already owns
//!   Ctrl+Space, `install` returns `Err` (never panics). Alt+Space and
//!   Super+Space are the usual alternatives. A Wayland-only session without
//!   XWayland has no X connection to grab and is reported as an error.
//! * Windows / wasm / mobile keep the original no-op behaviour.

// The macOS sink and its helpers are intentionally unused on other targets.
#![allow(dead_code)]

use crate::app::App;
use super::RuntimeEvent;
use winit::event_loop::EventLoopProxy;

#[cfg(target_os = "macos")]
use block2::StackBlock;
#[cfg(target_os = "macos")]
use objc2::{rc::Retained, runtime::AnyObject};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};
#[cfg(target_os = "macos")]
use std::ptr::NonNull;

#[cfg(target_os = "linux")]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::{self, ConnectionExt as _}},
};

/// Platform-independent modifier bits used by [`matches_chord`]. Plain `u16`
/// values keep the matching logic pin-able without linking AppKit or Xlib.
pub const MOD_COMMAND: u16 = 1 << 0;
pub const MOD_OPTION: u16 = 1 << 1;
pub const MOD_CONTROL: u16 = 1 << 2;
pub const MOD_SHIFT: u16 = 1 << 3;

/// Virtual key code for Space in the macOS ANSI key layout.
pub const SPACE_KEY_CODE: u16 = 49;

/// Raw X11 modifier bits from `<X11/X.h>` / XPROTO. Used by
/// [`modifier_mask_from_x11_state`] to translate a `KeyPress.state` into the
/// platform-independent bits above. Lock (CapsLock) and Mod2 (NumLock) are
/// deliberately ignored: they are lock-style modifiers that commonly stay on
/// and must not veto an otherwise exact chord.
pub const X11_SHIFT_MASK: u16 = 1 << 0;
pub const X11_LOCK_MASK: u16 = 1 << 1;
pub const X11_CONTROL_MASK: u16 = 1 << 2;
pub const X11_MOD1_MASK: u16 = 1 << 3; // Alt on typical X11 layouts.
pub const X11_MOD4_MASK: u16 = 1 << 6; // Super / Windows key.

/// `XK_space` keysym. The live keycode is resolved from the X server's keyboard
/// mapping (keycodes are layout-dependent); this is only the lookup target.
pub const X11_SPACE_KEYSYM: u32 = 0x0020;
/// Fallback keycode used when `GetKeyboardMapping` does not report `XK_space`.
/// 65 is the standard evdev/Xorg keycode for Space.
pub const X11_SPACE_KEYCODE_FALLBACK: u16 = 65;

/// A key plus an exact set of required modifiers. Unspecified modifiers must
/// be *absent* for a match, so e.g. Shift+Ctrl+Space will not fire Ctrl+Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeyChord {
    pub(crate) key_code: u16,
    pub(crate) command: bool,
    pub(crate) option: bool,
    pub(crate) control: bool,
    pub(crate) shift: bool,
}

impl HotkeyChord {
    /// Build a chord from a key code and an exact modifier set.
    pub const fn new(
        key_code: u16,
        command: bool,
        option: bool,
        control: bool,
        shift: bool,
    ) -> Self {
        Self {
            key_code,
            command,
            option,
            control,
            shift,
        }
    }

    /// Raycast-like macOS default: Option+Space.
    pub const fn option_space() -> Self {
        Self::new(SPACE_KEY_CODE, false, true, false, false)
    }

    /// Linux/X11 default: Ctrl+Space. Uses the standard Space keycode as the
    /// stable representative; `install` re-resolves the live keycode at runtime.
    pub const fn control_space() -> Self {
        Self::new(X11_SPACE_KEYCODE_FALLBACK, false, false, true, false)
    }

    /// The `MOD_*` bit mask this chord requires.
    pub const fn modifier_mask(&self) -> u16 {
        let mut mask = 0;
        if self.command {
            mask |= MOD_COMMAND;
        }
        if self.option {
            mask |= MOD_OPTION;
        }
        if self.control {
            mask |= MOD_CONTROL;
        }
        if self.shift {
            mask |= MOD_SHIFT;
        }
        mask
    }

    /// Stable id carried by [`RuntimeEvent::GlobalHotkey`]: key code in the low
    /// 16 bits, modifier mask in the high 16 bits.
    pub const fn chord_id(&self) -> u32 {
        self.key_code as u32 | ((self.modifier_mask() as u32) << 16)
    }
}

/// Id of the built-in Option+Space preset; used by the zero-argument
/// [`on_global_hotkey`] convenience dispatcher.
#[allow(dead_code)]
pub const DEFAULT_HOTKEY_CHORD_ID: u32 = HotkeyChord::option_space().chord_id();

/// Id of the built-in Linux Ctrl+Space preset (fallback keycode). Distinct from
/// [`DEFAULT_HOTKEY_CHORD_ID`] because both the keycode and modifier differ.
pub const LINUX_HOTKEY_CHORD_ID: u32 = HotkeyChord::control_space().chord_id();

/// Pure chord matcher: exact key code and exact modifier set. Free of AppKit
/// and x11rb types so it can be exercised on any host via the pins below.
pub fn matches_chord(event_code: u16, event_flags: u16, chord: &HotkeyChord) -> bool {
    event_code == chord.key_code && event_flags == chord.modifier_mask()
}

/// Translate a raw X11 `KeyPress.state` into the platform-independent `MOD_*`
/// mask. Pure: no X connection is needed, so near-misses can be pinned.
pub fn modifier_mask_from_x11_state(state: u16) -> u16 {
    let mut mask = 0;
    if state & X11_SHIFT_MASK != 0 {
        mask |= MOD_SHIFT;
    }
    if state & X11_CONTROL_MASK != 0 {
        mask |= MOD_CONTROL;
    }
    if state & X11_MOD1_MASK != 0 {
        mask |= MOD_OPTION; // Alt
    }
    if state & X11_MOD4_MASK != 0 {
        mask |= MOD_COMMAND; // Super
    }
    // X11_LOCK_MASK (CapsLock) and Mod2 (NumLock) are intentionally ignored.
    mask
}

/// Convenience dispatcher for the default (Option+Space) chord.
///
/// TODO(parent): in `event_handler.rs`, prefer
/// [`dispatch_global_hotkey`](dispatch_global_hotkey) with the `chord_id`
/// carried by `RuntimeEvent::GlobalHotkey` when more than one chord can be
/// installed; this wrapper exists for the single default-chord case.
#[allow(dead_code)]
pub(crate) fn on_global_hotkey<A: App>(app: &mut A) {
    dispatch_global_hotkey(app, DEFAULT_HOTKEY_CHORD_ID);
}

/// Dispatch a matched chord's id to the host app's [`App::on_global_hotkey`].
#[allow(dead_code)]
pub(crate) fn dispatch_global_hotkey<A: App>(app: &mut A, chord_id: u32) {
    app.on_global_hotkey(chord_id);
}

/// Install the default global monitor into `slot` if empty. Kept here so the
/// event-loop bootstrap only needs a one-line call.
#[cfg(target_os = "macos")]
pub(crate) fn ensure_default_monitor(
    slot: &mut Option<NativeHotkeyMonitor>,
    proxy: EventLoopProxy<RuntimeEvent>,
) {
    if slot.is_none() {
        match NativeHotkeyMonitor::install(proxy, HotkeyChord::option_space()) {
            Ok(monitor) => *slot = Some(monitor),
            Err(error) => eprintln!("Ame UI could not enable global hotkeys: {error}"),
        }
    }
}

/// Linux: install Ctrl+Space on a dedicated X11 connection. Called once from
/// `run_on_event_loop`, which keeps the returned monitor alive for the process.
#[cfg(target_os = "linux")]
pub(crate) fn ensure_default_monitor(
    slot: &mut Option<NativeHotkeyMonitor>,
    proxy: EventLoopProxy<RuntimeEvent>,
) {
    if slot.is_none() {
        match NativeHotkeyMonitor::install(proxy, HotkeyChord::control_space()) {
            Ok(monitor) => *slot = Some(monitor),
            Err(error) => eprintln!("Ame UI could not enable global hotkeys: {error}"),
        }
    }
}

/// Windows: install Ctrl+Space via `RegisterHotKey` on a dedicated message thread.
#[cfg(target_os = "windows")]
pub(crate) fn ensure_default_monitor(
    slot: &mut Option<NativeHotkeyMonitor>,
    proxy: EventLoopProxy<RuntimeEvent>,
) {
    if slot.is_none() {
        match NativeHotkeyMonitor::install(proxy, HotkeyChord::control_space()) {
            Ok(monitor) => *slot = Some(monitor),
            Err(error) => eprintln!("Ame UI could not enable global hotkeys: {error}"),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub(crate) fn ensure_default_monitor(
    _slot: &mut Option<NativeHotkeyMonitor>,
    _proxy: EventLoopProxy<RuntimeEvent>,
) {
}

/// Pure helper converting [`HotkeyChord`] into Win32 `RegisterHotKey`
/// `(fsModifiers, vk)` flags (`MOD_ALT=1, MOD_CONTROL=2, MOD_SHIFT=4, MOD_WIN=8, MOD_NOREPEAT=0x4000`).
pub fn win32_modifiers_and_vk(chord: &HotkeyChord) -> (u32, u32) {
    let mut mods: u32 = 0x4000; // MOD_NOREPEAT
    if chord.option {
        mods |= 0x0001; // MOD_ALT
    }
    if chord.control {
        mods |= 0x0002; // MOD_CONTROL
    }
    if chord.shift {
        mods |= 0x0004; // MOD_SHIFT
    }
    if chord.command {
        mods |= 0x0008; // MOD_WIN
    }
    let vk = match chord.key_code {
        SPACE_KEY_CODE | X11_SPACE_KEYCODE_FALLBACK => 0x20, // VK_SPACE
        other => u32::from(other),
    };
    (mods, vk)
}

#[cfg(target_os = "macos")]
pub(crate) struct NativeHotkeyMonitor {
    token: Retained<AnyObject>,
}

#[cfg(target_os = "macos")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        let chord_id = chord.chord_id();
        // `FlagsChanged` is intentionally omitted: a chord fires on the key
        // press only, not again when a modifier is released.
        let handler = StackBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit supplies a live event for the callback duration.
            let event = unsafe { event.as_ref() };
            // SAFETY: keyCode and modifierFlags are metadata valid on every
            // NSEvent, matching the local stylus monitor's usage.
            let code = unsafe { event.keyCode() } as u16;
            let flags = unsafe { event.modifierFlags() };
            if matches_chord(code, modifier_mask_from_flags(flags), &chord) {
                let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
            }
            // Global monitor blocks return `()`; there is no event to hand
            // back, so a match is simply not forwarded anywhere else.
        })
        .copy();

        // SAFETY: called on winit's main event-loop thread; AppKit retains the
        // copied block for the lifetime of the returned monitor token.
        let token = unsafe {
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
        }
        .ok_or_else(|| "AppKit refused to install a global hotkey monitor".to_owned())?;
        Ok(Self { token })
    }
}

#[cfg(target_os = "macos")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        // SAFETY: this token is the exact object returned by AppKit's API.
        unsafe { NSEvent::removeMonitor(&self.token) };
    }
}

#[cfg(target_os = "macos")]
fn modifier_mask_from_flags(flags: NSEventModifierFlags) -> u16 {
    let mut mask = 0;
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagCommand) {
        mask |= MOD_COMMAND;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagOption) {
        mask |= MOD_OPTION;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagControl) {
        mask |= MOD_CONTROL;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagShift) {
        mask |= MOD_SHIFT;
    }
    mask
}

/// Resolve the X11 keycode that currently produces `XK_space`. X keycodes are
/// layout-dependent, so this reads the live keyboard mapping via the core
/// XPROTO `GetKeyboardMapping` request and falls back to the standard evdev
/// keycode if the keysym is not present.
#[cfg(target_os = "linux")]
fn resolve_space_keycode(
    conn: &x11rb::rust_connection::RustConnection,
) -> Result<u8, String> {
    let setup = conn.setup();
    let first = setup.min_keycode;
    let last = setup.max_keycode;
    if first > last {
        return Err("X11 keyboard mapping has an empty keycode range".to_owned());
    }
    // Keycodes are inclusive (XPROTO min/max are typically 8..=255); compute
    // the count in a wider type so the +1 can never overflow a u8.
    let count = (u16::from(last) - u16::from(first) + 1) as u8;
    let reply = conn
        .get_keyboard_mapping(first, count)
        .map_err(|error| format!("X11 GetKeyboardMapping request failed: {error}"))?
        .reply()
        .map_err(|error| format!("X11 GetKeyboardMapping reply failed: {error}"))?;
    let per_keycode = reply.keysyms_per_keycode.max(1) as usize;
    for (index, &keysym) in reply.keysyms.iter().enumerate() {
        if keysym == X11_SPACE_KEYSYM {
            let keycode = first as usize + index / per_keycode;
            if keycode <= last as usize {
                return Ok(keycode as u8);
            }
        }
    }
    Ok(X11_SPACE_KEYCODE_FALLBACK as u8)
}

/// Convert a chord's platform-independent modifiers into an X11 `ModMask`.
/// Super is Mod4 and Alt is Mod1 on conventional X11 layouts.
#[cfg(target_os = "linux")]
fn x11_mod_mask(chord: &HotkeyChord) -> xproto::ModMask {
    let mut mask = xproto::ModMask::default();
    if chord.command {
        mask |= xproto::ModMask::M4;
    }
    if chord.option {
        mask |= xproto::ModMask::M1;
    }
    if chord.control {
        mask |= xproto::ModMask::CONTROL;
    }
    if chord.shift {
        mask |= xproto::ModMask::SHIFT;
    }
    mask
}

/// Linux/X11 monitor. The grab is owned by a worker thread on its own X
/// connection; dropping the monitor only flips a stop flag — the worker
/// ungrabs the key before it exits (within one poll interval).
#[cfg(target_os = "linux")]
pub(crate) struct NativeHotkeyMonitor {
    stop: Arc<AtomicBool>,
}

#[cfg(target_os = "linux")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err("DISPLAY is not set; X11 global hotkeys are unavailable".to_owned());
        }
        // A dedicated connection keeps the grab independent of winit's own X
        // connection and of any other client in the process.
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|error| format!("could not connect to X11: {error}"))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| format!("X11 screen {screen_num} is missing from the setup"))?
            .root;
        let keycode = resolve_space_keycode(&conn)?;
        let grab_modifiers = x11_mod_mask(&chord);

        // owner_events = false: the chord is delivered to this connection on
        // the root window regardless of which application has focus.
        conn.grab_key(
            false,
            root,
            grab_modifiers,
            keycode,
            xproto::GrabMode::ASYNC,
            xproto::GrabMode::ASYNC,
        )
        .map_err(|error| format!("XGrabKey request failed: {error}"))?
        .check()
        .map_err(|error| {
            format!("XGrabKey refused the chord (already grabbed by another client?): {error}")
        })?;
        conn.flush()
            .map_err(|error| format!("could not flush the X11 grab: {error}"))?;

        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        // The live keycode replaces the preset's representative keycode; only
        // Space is meaningful here, the modifier set comes from `chord`.
        let effective = HotkeyChord::new(
            keycode as u16,
            chord.command,
            chord.option,
            chord.control,
            chord.shift,
        );
        let chord_id = effective.chord_id();

        std::thread::Builder::new()
            .name("ame-global-hotkey-x11".to_owned())
            .spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    match conn.poll_for_event() {
                        Ok(Some(Event::KeyPress(event))) => {
                            // KeyPress.state is an x11rb `KeyButMask` newtype;
                            // the pure matcher works on its raw u16 bits.
                            let flags = modifier_mask_from_x11_state(u16::from(event.state));
                            if matches_chord(event.detail as u16, flags, &effective) {
                                let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
                            }
                        }
                        Ok(Some(_)) | Ok(None) => {
                            // Short poll keeps the stop flag responsive.
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(error) => {
                            eprintln!("Ame UI X11 hotkey listener stopped: {error}");
                            break;
                        }
                    }
                }
                let _ = conn.ungrab_key(keycode, root, grab_modifiers);
                let _ = conn.flush();
            })
            .map_err(|error| format!("could not spawn the X11 hotkey thread: {error}"))?;
        Ok(Self { stop })
    }
}

#[cfg(target_os = "linux")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_os = "windows")]
pub(crate) struct NativeHotkeyMonitor {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        use core::ffi::c_void;
        use std::sync::mpsc;

        const WM_HOTKEY: u32 = 0x0312;
        const WM_QUIT: u32 = 0x0012;
        const HOTKEY_ID: i32 = 1;

        #[repr(C)]
        struct Msg {
            hwnd: *mut c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            time: u32,
            pt_x: i32,
            pt_y: i32,
        }

        #[link(name = "user32")]
        unsafe extern "system" {
            fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
            fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
            fn GetMessageW(lp_msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
            fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThreadId() -> u32;
        }

        let (mods, vk) = win32_modifiers_and_vk(&chord);
        let chord_id = chord.chord_id();
        let (tx, rx) = mpsc::channel::<Result<u32, String>>();
        let join = std::thread::Builder::new()
            .name("ame-win32-hotkey".to_owned())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                if RegisterHotKey(core::ptr::null_mut(), HOTKEY_ID, mods, vk) == 0 {
                    let _ = tx.send(Err("Win32 RegisterHotKey failed (already claimed)".to_owned()));
                    return;
                }
                let _ = tx.send(Ok(tid));
                let mut msg = core::mem::zeroed::<Msg>();
                while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && msg.wparam == HOTKEY_ID as usize {
                        let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
                    }
                    if msg.message == WM_QUIT {
                        break;
                    }
                }
                let _ = UnregisterHotKey(core::ptr::null_mut(), HOTKEY_ID);
            })
            .map_err(|error| format!("could not spawn the Win32 hotkey thread: {error}"))?;

        let thread_id = rx
            .recv()
            .map_err(|_| "Win32 hotkey thread terminated unexpectedly".to_owned())??;
        Ok(Self {
            thread_id,
            join: Some(join),
        })
    }
}

#[cfg(target_os = "windows")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, 0x0012 /* WM_QUIT */, 0, 0);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub(crate) struct NativeHotkeyMonitor {
    token: (),
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        _proxy: EventLoopProxy<RuntimeEvent>,
        _chord: HotkeyChord,
    ) -> Result<Self, String> {
        Err("global hotkeys are only supported on desktop targets".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HotkeyChord, MOD_COMMAND, MOD_OPTION, MOD_SHIFT, matches_chord,
        modifier_mask_from_x11_state, X11_CONTROL_MASK, X11_LOCK_MASK, X11_MOD1_MASK,
        X11_MOD4_MASK, X11_SPACE_KEYCODE_FALLBACK,
    };
    use super::{MOD_CONTROL, SPACE_KEY_CODE};

    #[test]
    fn exact_chord_matches() {
        let chord = HotkeyChord {
            key_code: 49,
            command: false,
            option: true,
            control: false,
            shift: false,
        };
        assert!(matches_chord(49, MOD_OPTION, &chord));
    }

    #[test]
    fn wrong_modifier_does_not_match() {
        let chord = HotkeyChord {
            key_code: 49,
            command: true,
            option: false,
            control: false,
            shift: false,
        };
        assert!(!matches_chord(49, MOD_OPTION, &chord));
        assert!(!matches_chord(49, MOD_COMMAND | MOD_OPTION, &chord));
    }

    #[test]
    fn wrong_key_does_not_match() {
        let chord = HotkeyChord::option_space();
        assert!(!matches_chord(36, MOD_OPTION, &chord)); // Return
    }

    #[test]
    fn option_space_preset_matches_and_has_stable_id() {
        let chord = HotkeyChord::option_space();
        assert_eq!(chord.key_code, SPACE_KEY_CODE);
        assert!(matches_chord(SPACE_KEY_CODE, MOD_OPTION, &chord));
        assert!(!matches_chord(SPACE_KEY_CODE, MOD_OPTION | MOD_SHIFT, &chord));
        assert_eq!(chord.chord_id(), 49 | (u32::from(MOD_OPTION) << 16));
    }

    #[test]
    fn linux_control_space_pure_core() {
        let chord = HotkeyChord::control_space();
        assert_eq!(chord.modifier_mask(), MOD_CONTROL);
        assert!(matches_chord(X11_SPACE_KEYCODE_FALLBACK, MOD_CONTROL, &chord));
        assert!(!matches_chord(X11_SPACE_KEYCODE_FALLBACK, MOD_OPTION, &chord));
        assert_eq!(
            modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_LOCK_MASK),
            MOD_CONTROL,
            "CapsLock must not veto the chord"
        );
        assert_eq!(
            modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_MOD1_MASK | X11_MOD4_MASK),
            MOD_CONTROL | MOD_OPTION | MOD_COMMAND
        );
        assert_ne!(chord.chord_id(), HotkeyChord::option_space().chord_id());
    }

    #[test]
    fn windows_chord_maps_modifiers_and_space_vk() {
        let ctrl = HotkeyChord::control_space();
        assert_eq!(super::win32_modifiers_and_vk(&ctrl), (0x4000 | 0x0002, 0x20));
        let opt = HotkeyChord::option_space();
        assert_eq!(super::win32_modifiers_and_vk(&opt), (0x4000 | 0x0001, 0x20));
    }
}
