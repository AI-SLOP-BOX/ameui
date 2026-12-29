//! OS-global hotkey sink, used to summon a panel from any application.
//!
//! * **macOS:** AppKit *global* + *local* event monitors for `KeyDown` events
//!   turn a matching chord into a [`RuntimeEvent::GlobalHotkey`] delivered
//!   through winit's proxy. The local monitor covers the app-while-focused
//!   case (a global monitor only sees other applications) and consumes the
//!   chord so it cannot fire twice. Default preset: Option+Space.
//! * **Linux/X11:** a dedicated `x11rb` connection grabs the chosen chord on
//!   the root window with `XGrabKey` (owner_events = false, exclusive) and a
//!   worker thread forwards matching `KeyPress` events through the same proxy.
//!   Default preset: **Ctrl+Space** — on Linux Option is Alt, and Alt+Space is
//!   commonly owned by window managers, so Control is the safer modifier.
//! * **Windows:** a dedicated message thread registers the chord with Win32
//!   `RegisterHotKey` and forwards `WM_HOTKEY` through the same proxy.
//!   Default preset: Ctrl+Space.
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
//! * wasm / mobile keep the original no-op behaviour.

// The macOS sink and its helpers are intentionally unused on other targets.
#![allow(dead_code)]

use super::RuntimeEvent;
use crate::app::App;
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
    protocol::{
        Event,
        xproto::{self, ConnectionExt as _},
    },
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
pub const DEFAULT_HOTKEY_CHORD_ID: u32 = HotkeyChord::option_space().chord_id();

/// Id of the built-in Linux Ctrl+Space preset (fallback keycode). Distinct from
/// [`DEFAULT_HOTKEY_CHORD_ID`] because both the keycode and modifier differ.
pub const LINUX_HOTKEY_CHORD_ID: u32 = HotkeyChord::control_space().chord_id();

/// Pure chord matcher: exact key code and exact modifier set. Free of AppKit
/// and x11rb types so it can be exercised on any host via the pins below.
pub fn matches_chord(event_code: u16, event_flags: u16, chord: &HotkeyChord) -> bool {
    event_code == chord.key_code && event_flags == chord.modifier_mask()
}

/// Normalizes a logical key string for layout-independent global hotkey matching.
///
/// Maps Space variants to `"space"`, ASCII letters to lowercase, ASCII digits
/// to themselves, and unshifted AZERTY top-row symbols (`&`, `é`, `"`, `'`,
/// `(`, `-`, `è`, `_`, `ç`, `à`) to their corresponding digit keys so numeric
/// shortcuts (`Ctrl+1`..`Ctrl+0`) match reliably across non-US layouts.
pub fn normalize_hotkey_logical_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if raw == " " || trimmed.eq_ignore_ascii_case("space") {
        return Some("space".to_owned());
    }
    let mut chars = trimmed.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let normalized = match ch {
        '0'..='9' => ch,
        'a'..='z' | 'A'..='Z' => ch.to_ascii_lowercase(),
        '&' => '1',
        'é' => '2',
        '"' => '3',
        '\'' => '4',
        '(' => '5',
        '-' => '6',
        'è' => '7',
        '_' => '8',
        'ç' => '9',
        'à' => '0',
        _ => return None,
    };
    Some(normalized.to_string())
}

/// Layout-independent chord matcher comparing normalized logical keys and exact
/// modifier bits instead of raw hardware key codes.
pub fn matches_logical_chord(
    event_key: &str,
    event_flags: u16,
    expected_key: &str,
    expected_flags: u16,
) -> bool {
    if event_flags != expected_flags {
        return false;
    }
    match (
        normalize_hotkey_logical_key(event_key),
        normalize_hotkey_logical_key(expected_key),
    ) {
        (Some(actual), Some(target)) => actual == target,
        _ => false,
    }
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
/// Multi-chord callers should prefer [`dispatch_global_hotkey`] with the
/// `chord_id` carried by `RuntimeEvent::GlobalHotkey` (as used by `host_hooks.rs`);
/// this wrapper exists for the single default-chord case.
pub(crate) fn on_global_hotkey<A: App>(app: &mut A) {
    dispatch_global_hotkey(app, DEFAULT_HOTKEY_CHORD_ID);
}

/// Dispatch a matched chord's id to the host app's [`App::on_global_hotkey`].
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

#[path = "native_hotkey_backends.rs"]
mod backends;
pub(crate) use backends::NativeHotkeyMonitor;

#[cfg(test)]
mod tests {
    use super::{
        HotkeyChord, MOD_COMMAND, MOD_OPTION, MOD_SHIFT, X11_CONTROL_MASK, X11_LOCK_MASK,
        X11_MOD1_MASK, X11_MOD4_MASK, X11_SPACE_KEYCODE_FALLBACK, matches_chord,
        modifier_mask_from_x11_state,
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
        assert!(!matches_chord(
            SPACE_KEY_CODE,
            MOD_OPTION | MOD_SHIFT,
            &chord
        ));
        assert_eq!(chord.chord_id(), 49 | (u32::from(MOD_OPTION) << 16));
    }

    #[test]
    fn linux_control_space_pure_core() {
        let chord = HotkeyChord::control_space();
        assert_eq!(chord.modifier_mask(), MOD_CONTROL);
        assert!(matches_chord(
            X11_SPACE_KEYCODE_FALLBACK,
            MOD_CONTROL,
            &chord
        ));
        assert!(!matches_chord(
            X11_SPACE_KEYCODE_FALLBACK,
            MOD_OPTION,
            &chord
        ));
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
        assert_eq!(
            super::win32_modifiers_and_vk(&ctrl),
            (0x4000 | 0x0002, 0x20)
        );
        let opt = HotkeyChord::option_space();
        assert_eq!(super::win32_modifiers_and_vk(&opt), (0x4000 | 0x0001, 0x20));
    }

    #[test]
    fn logical_chord_matches_azerty_digits_and_case_insensitive_letters() {
        assert!(super::matches_logical_chord(
            "&",
            MOD_CONTROL,
            "1",
            MOD_CONTROL
        ));
        assert!(super::matches_logical_chord(
            "é",
            MOD_CONTROL,
            "2",
            MOD_CONTROL
        ));
        assert!(super::matches_logical_chord(
            "à",
            MOD_CONTROL,
            "0",
            MOD_CONTROL
        ));
        assert!(super::matches_logical_chord(
            "K",
            MOD_COMMAND,
            "k",
            MOD_COMMAND
        ));
        assert!(super::matches_logical_chord(
            " ", MOD_OPTION, "Space", MOD_OPTION
        ));
        assert!(!super::matches_logical_chord(
            "&",
            MOD_CONTROL | MOD_SHIFT,
            "1",
            MOD_CONTROL
        ));
        assert!(!super::matches_logical_chord(
            "é",
            MOD_CONTROL,
            "1",
            MOD_CONTROL
        ));
    }
}
