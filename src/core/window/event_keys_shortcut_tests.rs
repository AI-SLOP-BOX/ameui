//! REQ-461 / wiring tests: real `AmeEvent::Key` values travelling through the
//! live dispatcher entry point (`AmeApplication::feed_key_sequences`) into the
//! `shortcut_sequence` two-stroke matcher.

use super::*;
use crate::key_sequence::{KEY_SEQUENCE_TARGET, SequenceScope};

struct ShortcutSeqApp {
    actions: Vec<String>,
    other_events: usize,
}

impl App for ShortcutSeqApp {
    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            target, action_id, ..
        } = event
            && target.0 == crate::shortcut_sequence::SHORTCUT_SEQUENCE_TARGET
        {
            self.actions.push(action_id.clone());
        } else {
            self.other_events += 1;
        }
    }
}

fn shortcut_seq_app() -> AmeApplication<ShortcutSeqApp> {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        ShortcutSeqApp {
            actions: Vec::new(),
            other_events: 0,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.register_shortcut_sequence("Ctrl+K", "Ctrl+C", "ame.shortcut.copy")
        .expect("registration succeeds");
    app
}

fn ctrl_modifiers() -> KeyModifiers {
    KeyModifiers {
        control: true,
        ..KeyModifiers::default()
    }
}

fn key_press(key: &str, modifiers: KeyModifiers) -> AmeEvent {
    AmeEvent::Key {
        key: key.to_owned(),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// PIN (REQ-461 / wiring): real key events for `Ctrl+K`, `Ctrl+C` travel
/// through the dispatcher's `feed_key_sequences` entry point and emit the
/// bound action only once both strokes have arrived.
#[test]
fn real_key_events_dispatch_shortcut_sequence_action() {
    let mut app = shortcut_seq_app();

    assert!(
        app.feed_key_sequences(&key_press("k", ctrl_modifiers())),
        "first stroke consumed by the matcher"
    );
    assert!(
        app.app.actions.is_empty(),
        "first stroke alone fires nothing"
    );

    assert!(
        app.feed_key_sequences(&key_press("c", ctrl_modifiers())),
        "second stroke consumed"
    );
    assert_eq!(app.app.actions, ["ame.shortcut.copy"]);

    assert!(
        !app.feed_key_sequences(&key_press("c", ctrl_modifiers())),
        "matcher is idle after firing"
    );
    assert_eq!(app.app.actions.len(), 1);
}

/// PIN (REQ-461 / wiring): a stroke that begins no registered sequence is
/// not consumed, so the dispatcher can still deliver it as a normal
/// single-stroke shortcut.
#[test]
fn real_key_events_leave_unrelated_single_stroke_unconsumed() {
    let mut app = shortcut_seq_app();
    assert!(!app.feed_key_sequences(&key_press("q", ctrl_modifiers())));
    assert!(app.app.actions.is_empty());
}

/// PIN (REQ-461 / wiring): both two-stroke matchers see the same live key
/// stream. Registering the same chord in each dispatches both actions.
#[test]
fn both_sequence_matchers_share_the_live_key_stream() {
    struct BothSeqApp {
        key_sequence: Vec<String>,
        shortcut_sequence: Vec<String>,
    }

    impl App for BothSeqApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                target, action_id, ..
            } = event
            {
                if target.0 == KEY_SEQUENCE_TARGET {
                    self.key_sequence.push(action_id.clone());
                } else if target.0 == crate::shortcut_sequence::SHORTCUT_SEQUENCE_TARGET {
                    self.shortcut_sequence.push(action_id.clone());
                }
            }
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        BothSeqApp {
            key_sequence: Vec::new(),
            shortcut_sequence: Vec::new(),
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.register_key_sequence("Ctrl+K", "Ctrl+C", SequenceScope::Global, "ame.key.copy")
        .expect("key sequence registers");
    app.register_shortcut_sequence("Ctrl+K", "Ctrl+C", "ame.shortcut.copy")
        .expect("shortcut sequence registers");

    app.feed_key_sequences(&key_press("k", ctrl_modifiers()));
    app.feed_key_sequences(&key_press("c", ctrl_modifiers()));

    assert_eq!(app.app.key_sequence, ["ame.key.copy"]);
    assert_eq!(app.app.shortcut_sequence, ["ame.shortcut.copy"]);
}

/// PIN (REQ-461 / wiring): releases and auto-repeat presses never reach
/// either matcher, so a held key cannot fire a chord by itself.
#[test]
fn key_release_and_repeat_do_not_reach_matchers() {
    let mut app = shortcut_seq_app();

    let release = AmeEvent::Key {
        key: "k".to_owned(),
        pressed: false,
        repeat: false,
        modifiers: ctrl_modifiers(),
    };
    let repeat = AmeEvent::Key {
        key: "k".to_owned(),
        pressed: true,
        repeat: true,
        modifiers: ctrl_modifiers(),
    };
    assert!(!app.feed_key_sequences(&release));
    assert!(!app.feed_key_sequences(&repeat));

    assert!(app.feed_key_sequences(&key_press("k", ctrl_modifiers())));
    assert!(app.app.actions.is_empty());
}

/// PIN (REQ-461 / wiring): a wrong second stroke delivered as a real key
/// event cancels the pending chord before the correct stroke arrives.
#[test]
fn real_key_events_wrong_second_stroke_cancels_shortcut_sequence() {
    let mut app = shortcut_seq_app();

    assert!(app.feed_key_sequences(&key_press("k", ctrl_modifiers())));
    assert!(!app.feed_key_sequences(&key_press("q", ctrl_modifiers())));
    assert!(!app.feed_key_sequences(&key_press("c", ctrl_modifiers())));
    assert!(app.app.actions.is_empty());
}

#[test]
fn escape_cancels_active_canvas_pointer_capture() {
    struct CaptureApp {
        phases: Vec<crate::app::CanvasPointerPhase>,
    }
    impl App for CaptureApp {
        fn on_event(&mut self, _event: &AmeEvent) {}

        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            self.phases.push(event.phase);
            false
        }
    }

    let context = StateContext::default();
    let mut app = AmeApplication::new(
        CaptureApp { phases: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.canvas_pointer_capture = Some(CanvasPointerCapture {
        canvas_id: "scene".to_owned(),
        pointer_id: None,
        kind: crate::app::CanvasPointerKind::Mouse,
        last_x: 12.0,
        last_y: 34.0,
        raw_delta_x: 0.0,
        raw_delta_y: 0.0,
    });
    app.dispatch_text_and_overlay_key_event(
        None,
        &AmeEvent::Key {
            key: "Named(Escape)".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        },
    );
    assert!(app.canvas_pointer_capture.is_none());
    assert_eq!(app.app.phases, [crate::app::CanvasPointerPhase::Cancelled]);
}

#[test]
fn named_and_uppercase_event_keys_complete_selected_shortcut_sequences() {
    let mut app = shortcut_seq_app();
    app.register_shortcut_sequence("Ctrl+Enter", "Ctrl+S", "ame.shortcut.submit")
        .expect("registration succeeds");

    assert!(app.feed_key_sequences(&key_press("Named(Enter)", ctrl_modifiers())));
    assert!(app.feed_key_sequences(&key_press("S", ctrl_modifiers())));
    assert_eq!(app.app.actions, ["ame.shortcut.submit"]);
}

#[test]
fn focus_loss_cancels_the_whole_interaction_state() {
    let mut app = shortcut_seq_app();
    app.text_selection.selecting_text = true;
    app.text_selection.text_drag_origin = Some((10.0, 10.0));
    app.text_selection.block_text_selection = true;
    app.pointer_gestures.space_pan_active = true;
    app.pointer_gestures.suppress_scroll_stop_click = true;
    app.pointer_gestures.native_pointer_confined = true;
    app.modifiers = ctrl_modifiers();

    app.handle_focus_lost();

    assert!(!app.text_selection.selecting_text);
    assert!(app.text_selection.text_drag_origin.is_none());
    assert!(!app.text_selection.block_text_selection);
    assert!(!app.pointer_gestures.space_pan_active);
    assert!(!app.pointer_gestures.suppress_scroll_stop_click);
    assert!(!app.pointer_gestures.native_pointer_confined);
    assert_eq!(app.modifiers, KeyModifiers::default());
}

/// PIN (#3185): a half-entered sequence expires after the configured timeout,
/// so a stale `Ctrl+K` never turns a later `Ctrl+C` into the chord. The live
/// `feed_key_sequences` path is exercised through real key events.
#[test]
fn expired_first_stroke_does_not_complete_after_timeout() {
    let mut app = shortcut_seq_app();
    app.set_shortcut_sequence_timeout(std::time::Duration::from_millis(20));
    assert_eq!(
        app.shortcut_sequence_timeout(),
        std::time::Duration::from_millis(20)
    );

    assert!(app.feed_key_sequences(&key_press("k", ctrl_modifiers())));
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(!app.app.actions.contains(&"ame.shortcut.copy".to_owned()));
    app.feed_key_sequences(&key_press("c", ctrl_modifiers()));
    assert!(
        app.app.actions.is_empty(),
        "an expired first stroke must not combine with a late second stroke"
    );

    // Inside a fresh window the sequence still fires normally.
    assert!(app.feed_key_sequences(&key_press("k", ctrl_modifiers())));
    assert!(app.feed_key_sequences(&key_press("c", ctrl_modifiers())));
    assert_eq!(app.app.actions, ["ame.shortcut.copy"]);
}

/// PIN (#3185): focus loss still cancels a pending first stroke.
#[test]
fn focus_loss_cancels_pending_shortcut_sequence() {
    let mut app = shortcut_seq_app();
    app.feed_key_sequences(&key_press("k", ctrl_modifiers()));
    app.handle_focus_lost();
    app.feed_key_sequences(&key_press("c", ctrl_modifiers()));
    assert!(app.app.actions.is_empty());
}
