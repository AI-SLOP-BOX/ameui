//! OS-global hotkey sink, used to summon a launcher from any application.
//!
//! On macOS this installs an AppKit *global* event monitor for `KeyDown`
//! events and translates a matching chord into a [`RuntimeEvent::GlobalHotkey`]
//! delivered through winit's proxy. The App trait hook is dispatched by the
//! separate [`on_global_hotkey`] / [`dispatch_global_hotkey`] helpers.
//!
//! Two practical caveats, both deliberate:
//! * macOS requires Accessibility (Input Monitoring) permission for a global
//!   monitor to receive other applications' key events. Without it AppKit may
//!   still hand back a token but no events will arrive.
//! * AppKit global-monitor blocks return `()`, not a filtered event, so unlike
//!   the stylus *local* monitor a matched chord cannot be consumed. The branch
//!   structure is kept identical; "consuming" simply means we do not forward
//!   the chord anywhere else.
//! * There is no Windows/Linux wiring: [`NativeHotkeyMonitor::install`]
//!   returns an error on other targets.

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

/// Platform-independent modifier bits used by [`matches_chord`]. Keeping this
/// as a plain `u16` lets the matching logic be pinned without linking AppKit.
const MOD_COMMAND: u16 = 1 << 0;
const MOD_OPTION: u16 = 1 << 1;
const MOD_CONTROL: u16 = 1 << 2;
const MOD_SHIFT: u16 = 1 << 3;

/// Virtual key code for Space in the macOS ANSI key layout.
const SPACE_KEY_CODE: u16 = 49;

/// A key plus an exact set of required modifiers. Unspecified modifiers must
/// be *absent* for a match, so e.g. Shift+Option+Space will not fire the
/// Option+Space preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HotkeyChord {
    pub(crate) key_code: u16,
    pub(crate) command: bool,
    pub(crate) option: bool,
    pub(crate) control: bool,
    pub(crate) shift: bool,
}

impl HotkeyChord {
    /// Raycast-like default: Option+Space.
    pub(crate) const fn option_space() -> Self {
        Self {
            key_code: SPACE_KEY_CODE,
            command: false,
            option: true,
            control: false,
            shift: false,
        }
    }

    /// The `MOD_*` bit mask this chord requires.
    pub(crate) const fn modifier_mask(&self) -> u16 {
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

    /// Stable id carried by [`RuntimeEvent::GlobalHotkey`]: key code in the
    /// low 16 bits, modifier mask in the high 16 bits.
    pub(crate) const fn chord_id(&self) -> u32 {
        self.key_code as u32 | ((self.modifier_mask() as u32) << 16)
    }
}

/// Id of the built-in Option+Space preset; used by the zero-argument
/// [`on_global_hotkey`] convenience dispatcher.
#[allow(dead_code)]
pub(crate) const DEFAULT_HOTKEY_CHORD_ID: u32 = HotkeyChord::option_space().chord_id();

/// Pure chord matcher: exact key code and exact modifier set. Free of AppKit
/// types so it can be exercised on any host via the inline pins below.
fn matches_chord(event_code: u16, event_flags: u16, chord: &HotkeyChord) -> bool {
    event_code == chord.key_code && event_flags == chord.modifier_mask()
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

/// Install the default Option+Space global monitor into `slot` if empty.
/// Kept here so the event loop only needs a one-line call.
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

#[cfg(not(target_os = "macos"))]
pub(crate) fn ensure_default_monitor(
    _slot: &mut Option<()>,
    _proxy: EventLoopProxy<RuntimeEvent>,
) {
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

#[cfg(not(target_os = "macos"))]
pub(crate) struct NativeHotkeyMonitor {
    token: (),
}

#[cfg(not(target_os = "macos"))]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        _proxy: EventLoopProxy<RuntimeEvent>,
        _chord: HotkeyChord,
    ) -> Result<Self, String> {
        Err("global hotkeys are only wired on macOS".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{HotkeyChord, MOD_COMMAND, MOD_OPTION, MOD_SHIFT, matches_chord};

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
        // An extra modifier must also veto an otherwise matching chord.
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
        assert_eq!(chord.key_code, 49);
        assert!(matches_chord(49, MOD_OPTION, &chord));
        assert!(!matches_chord(49, MOD_OPTION | MOD_SHIFT, &chord));
        assert_eq!(chord.chord_id(), 49 | (u32::from(MOD_OPTION) << 16));
    }
}
