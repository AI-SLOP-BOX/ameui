//! REQ-576 pins for the Linux/X11 OS-global hotkey's *pure* core.
//!
//! The real X11 side (DISPLAY connection, XGrabKey, the worker thread) needs a
//! live X server and is intentionally NOT exercised here — it is cfg-gated to
//! Linux and would make the suite host-dependent. Everything that can be
//! decided without a display server is pinned through the public API exposed
//! by `core::window::native_hotkey`.

use ame_ui::core::window::native_hotkey::{
    HotkeyChord, LINUX_HOTKEY_CHORD_ID, MOD_COMMAND, MOD_CONTROL, MOD_OPTION, MOD_SHIFT,
    X11_CONTROL_MASK, X11_LOCK_MASK, X11_MOD1_MASK, X11_MOD4_MASK, X11_SHIFT_MASK,
    X11_SPACE_KEYCODE_FALLBACK, matches_chord, modifier_mask_from_x11_state,
};

/// Fixture: the built-in Linux Ctrl+Space preset.
fn linux_chord() -> HotkeyChord {
    HotkeyChord::control_space()
}

/// PIN 1: `chord_id` is exactly `keycode | (modifier_mask << 16)` and the
/// chosen Linux chord encodes to a value distinct from both the macOS preset
/// and from near-miss chords (different keycode, different modifier).
#[test]
fn chord_id_encoding_is_stable_and_distinct() {
    let chord = linux_chord();
    let expected = u32::from(X11_SPACE_KEYCODE_FALLBACK) | (u32::from(MOD_CONTROL) << 16);
    assert_eq!(chord.chord_id(), expected);
    assert_eq!(LINUX_HOTKEY_CHORD_ID, expected);

    // The high half carries modifiers; the low half carries the keycode.
    assert_eq!(
        chord.chord_id() & 0xFFFF,
        u32::from(X11_SPACE_KEYCODE_FALLBACK)
    );
    assert_eq!(chord.chord_id() >> 16, u32::from(MOD_CONTROL));

    // Same keycode + a different modifier => different id.
    let wrong_modifier = HotkeyChord::new(X11_SPACE_KEYCODE_FALLBACK, false, true, false, false);
    assert_ne!(chord.chord_id(), wrong_modifier.chord_id());
    // Same modifier + a different keycode => different id.
    let wrong_key = HotkeyChord::new(X11_SPACE_KEYCODE_FALLBACK + 1, false, false, true, false);
    assert_ne!(chord.chord_id(), wrong_key.chord_id());
    // Distinct from the macOS Option+Space preset id.
    assert_ne!(chord.chord_id(), HotkeyChord::option_space().chord_id());
}

/// PIN 2: the Linux modifier mask is Ctrl *only*. Every near-miss (missing
/// Ctrl, or an extra Command/Option/Shift) is rejected. Also pins that the
/// four `MOD_*` bits are genuinely distinct, so swapping two constants cannot
/// silently pass.
#[test]
fn control_space_modifier_mask_is_exact() {
    let chord = linux_chord();
    assert_eq!(chord.modifier_mask(), MOD_CONTROL);
    assert_eq!(chord.modifier_mask() & MOD_COMMAND, 0);
    assert_eq!(chord.modifier_mask() & MOD_OPTION, 0);
    assert_eq!(chord.modifier_mask() & MOD_SHIFT, 0);

    // The bit values themselves are stable and pairwise distinct.
    assert_ne!(MOD_COMMAND, MOD_OPTION);
    assert_ne!(MOD_COMMAND, MOD_CONTROL);
    assert_ne!(MOD_CONTROL, MOD_SHIFT);
    assert_eq!(MOD_CONTROL, 1 << 2);

    // Near-miss chords must not produce the same mask.
    assert_eq!(
        HotkeyChord::new(X11_SPACE_KEYCODE_FALLBACK, false, false, false, false).modifier_mask(),
        0
    );
    assert_ne!(
        HotkeyChord::new(X11_SPACE_KEYCODE_FALLBACK, false, false, true, true).modifier_mask(),
        MOD_CONTROL
    );
    assert_eq!(
        HotkeyChord::new(X11_SPACE_KEYCODE_FALLBACK, false, false, true, true).modifier_mask(),
        MOD_CONTROL | MOD_SHIFT
    );
}

/// PIN 3: the pure `matches_chord` accepts only the exact keycode + exact
/// modifier set for the Linux chord. Wrong key, missing Ctrl and extra
/// modifiers are all rejected — this is the logic the X11 worker thread uses
/// after translating a raw `KeyPress.state`.
#[test]
fn matches_chord_accepts_only_control_space() {
    let chord = linux_chord();

    assert!(matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        MOD_CONTROL,
        &chord
    ));

    // No modifier, wrong modifier, or an added modifier => no fire.
    assert!(!matches_chord(X11_SPACE_KEYCODE_FALLBACK, 0, &chord));
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        MOD_OPTION,
        &chord
    ));
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        MOD_COMMAND,
        &chord
    ));
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        MOD_CONTROL | MOD_SHIFT,
        &chord
    ));
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        MOD_CONTROL | MOD_OPTION,
        &chord
    ));

    // Correct modifiers but wrong key => no fire.
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK + 1,
        MOD_CONTROL,
        &chord
    ));
}

/// PIN 4: translating a raw X11 modifier state preserves that exactness.
/// CapsLock/X11_LOCK_MASK and NumLock bits must not veto the chord, while
/// Shift/Alt/Super must map to their platform-independent bits so the extra
/// modifier is rejected by `matches_chord`.
#[test]
fn x11_state_conversion_is_exact_and_pin_consistent() {
    let chord = linux_chord();

    // Exact Ctrl+Space state matches.
    assert_eq!(modifier_mask_from_x11_state(X11_CONTROL_MASK), MOD_CONTROL);
    assert!(matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        modifier_mask_from_x11_state(X11_CONTROL_MASK),
        &chord
    ));

    // Lock-style modifiers are ignored, so the chord still fires.
    assert_eq!(
        modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_LOCK_MASK),
        MOD_CONTROL
    );

    // Every held down modifier is translated, so the chord is vetoed.
    assert_eq!(
        modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_SHIFT_MASK),
        MOD_CONTROL | MOD_SHIFT
    );
    assert_eq!(
        modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_MOD1_MASK),
        MOD_CONTROL | MOD_OPTION
    );
    assert_eq!(
        modifier_mask_from_x11_state(X11_CONTROL_MASK | X11_MOD4_MASK),
        MOD_CONTROL | MOD_COMMAND
    );
    for state in [
        X11_CONTROL_MASK | X11_SHIFT_MASK,
        X11_CONTROL_MASK | X11_MOD1_MASK,
        X11_CONTROL_MASK | X11_MOD4_MASK,
    ] {
        assert!(!matches_chord(
            X11_SPACE_KEYCODE_FALLBACK,
            modifier_mask_from_x11_state(state),
            &chord
        ));
    }

    // No Ctrl at all cannot match.
    assert_eq!(modifier_mask_from_x11_state(X11_SHIFT_MASK), MOD_SHIFT);
    assert!(!matches_chord(
        X11_SPACE_KEYCODE_FALLBACK,
        modifier_mask_from_x11_state(X11_SHIFT_MASK),
        &chord
    ));
}
