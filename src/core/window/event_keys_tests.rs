use super::*;
use crate::key_sequence::{KEY_SEQUENCE_TARGET, SequenceScope};

struct SeqApp {
    actions: Vec<String>,
    other_events: usize,
}

impl App for SeqApp {
    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            target, action_id, ..
        } = event
            && target.0 == KEY_SEQUENCE_TARGET
        {
            self.actions.push(action_id.clone());
        } else {
            self.other_events += 1;
        }
    }
}

fn seq_app() -> AmeApplication<SeqApp> {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        SeqApp {
            actions: Vec::new(),
            other_events: 0,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.register_key_sequence("Cmd+K", "Cmd+S", SequenceScope::Global, "ame.sequence.save")
        .expect("registration succeeds");
    app
}

fn cmd_k() -> KeyModifiers {
    KeyModifiers {
        super_key: true,
        ..KeyModifiers::default()
    }
}

/// PIN (REQ-461 / wiring): the dispatcher reserves the first stroke and
/// emits the bound action only once the correct second stroke arrives.
#[test]
fn dispatched_two_stroke_sequence_emits_bound_action() {
    let mut app = seq_app();

    assert!(app.feed_key_sequence("k", cmd_k()), "first stroke consumed");
    assert!(
        app.app.actions.is_empty(),
        "first stroke alone fires no action"
    );

    assert!(
        app.feed_key_sequence("s", cmd_k()),
        "second stroke consumed"
    );
    assert_eq!(app.app.actions, ["ame.sequence.save"]);

    // The matcher is idle again; a lone second stroke does nothing.
    assert!(!app.feed_key_sequence("s", cmd_k()));
    assert_eq!(app.app.actions.len(), 1);
}

/// PIN (REQ-461 / wiring): a wrong second key cancels the dispatched
/// sequence, so the correct key arriving later cannot fire the action.
#[test]
fn dispatched_wrong_second_key_cancels() {
    let mut app = seq_app();

    assert!(app.feed_key_sequence("k", cmd_k()));
    assert!(
        !app.feed_key_sequence("q", cmd_k()),
        "wrong key not consumed"
    );
    assert!(
        !app.feed_key_sequence("s", cmd_k()),
        "stale second not consumed"
    );
    assert!(
        app.app.actions.is_empty(),
        "no action fires after cancellation"
    );
}

/// PIN (REQ-461 / wiring): losing focus clears the pending stroke.
#[test]
fn focus_loss_clears_dispatched_pending() {
    let mut app = seq_app();

    assert!(app.feed_key_sequence("k", cmd_k()));
    app.key_sequences.reset();
    assert!(!app.feed_key_sequence("s", cmd_k()));
    assert!(app.app.actions.is_empty());
}

#[test]
fn ime_next_advances_across_fields_in_the_same_row() {
    use crate::view::{TextFieldView, View};

    let state_context = StateContext::default();
    let tree = View::HStack(vec![
        View::TextField(TextFieldView::new("", "first")),
        View::TextField(TextFieldView::new("", "second")),
    ])
    .build()
    .expect("fields build")
    .tree;
    let mut app = AmeApplication::new(
        SeqApp {
            actions: Vec::new(),
            other_events: 0,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.last_view_tree = Some(std::sync::Arc::new(tree.clone()));
    let mut states = state_context.view_state_store();
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 120,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("fields draw");
    assert!(app.widgets.move_focus(false));
    let first = app.widgets.focused_text_field_identity().cloned();
    assert!(app.handle_ime_action(crate::platform::ImeAction::Next));
    let second = app.widgets.focused_text_field_identity().cloned();
    assert!(second.is_some());
    assert_ne!(first, second);
}

#[test]
fn ime_action_ignored_during_composition_and_without_text_focus() {
    let mut app = seq_app();
    app.ime_composing = true;
    assert!(!app.handle_ime_action(crate::platform::ImeAction::Send));
    assert!(!app.handle_ime_action(crate::platform::ImeAction::Next));
    assert!(!app.handle_ime_action(crate::platform::ImeAction::Default));
    assert_eq!(app.app.other_events, 0);

    app.ime_composing = false;
    assert!(!app.handle_ime_action(crate::platform::ImeAction::Search));
    assert_eq!(app.app.other_events, 0);
}

#[test]
fn ime_action_clears_and_skips_recent_ime_commit_suppression() {
    let mut app = seq_app();
    app.last_ime_commit_at = Some(std::time::Instant::now());
    assert!(!app.handle_ime_action(crate::platform::ImeAction::Done));
    assert!(app.last_ime_commit_at.is_none());
    assert_eq!(app.app.other_events, 0);
}
