//! Headless pins for `ame_ui::launcher_input`.
//!
//! The discriminating properties are: relative steps wrap or clamp according to
//! the configured edge behaviour (and nothing else does), every real query
//! change resets the selection to index 0, Escape clears the query *before* it
//! hides, Enter opens the exact highlighted index, Ctrl+N/P and the vim keys
//! produce byte-identical effect traces, and a changing result count can never
//! leave a stale out-of-range selection behind.

use ame_ui::{
    KeyModifiers,
    launcher_input::{EdgeBehavior, LauncherInput, NavEffect, NavKey},
};

fn input(result_count: usize) -> LauncherInput {
    LauncherInput::new(result_count)
}

#[test]
fn relative_steps_wrap_or_clamp_while_absolute_jumps_always_clamp() {
    let mut wrap = input(5);
    assert_eq!(wrap.selected(), 0);
    assert_eq!(wrap.handle(NavKey::Up), NavEffect::Select(4));
    assert_eq!(wrap.handle(NavKey::Down), NavEffect::Select(0));
    assert_eq!(wrap.handle(NavKey::Down), NavEffect::Select(1));
    assert_eq!(wrap.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(wrap.handle(NavKey::Up), NavEffect::Select(4));

    let mut clamp = input(5).with_edge_behavior(EdgeBehavior::Clamp);
    assert_eq!(clamp.edge_behavior(), EdgeBehavior::Clamp);
    assert_eq!(clamp.handle(NavKey::Up), NavEffect::None);
    assert_eq!(clamp.selected(), 0, "clamped boundary must not move");
    assert_eq!(clamp.handle(NavKey::End), NavEffect::Select(4));
    assert_eq!(clamp.handle(NavKey::Down), NavEffect::None);
    assert_eq!(clamp.selected(), 4);
    assert_eq!(clamp.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(clamp.handle(NavKey::Tab), NavEffect::Select(1));

    clamp.set_edge_behavior(EdgeBehavior::Wrap);
    assert_eq!(clamp.edge_behavior(), EdgeBehavior::Wrap);
    assert_eq!(clamp.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(clamp.handle(NavKey::Up), NavEffect::Select(4));
}

#[test]
fn query_edits_reset_selection() {
    let mut launcher = input(8);
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(1));
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(2));
    assert_eq!(launcher.handle(NavKey::Char('a')), NavEffect::Select(0));
    assert_eq!(launcher.query(), "a");
    assert_eq!(launcher.selected(), 0, "typing resets to the first result");

    assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(1));
    assert_eq!(launcher.handle(NavKey::Backspace), NavEffect::Select(0));
    assert_eq!(launcher.query(), "");
    assert_eq!(launcher.handle(NavKey::Backspace), NavEffect::None);
    assert_eq!(launcher.query(), "", "backspace on empty stays empty");

    assert_eq!(launcher.handle(NavKey::End), NavEffect::Select(7));
    assert_eq!(launcher.set_query("open"), NavEffect::Select(0));
    assert_eq!(launcher.query(), "open");
    assert_eq!(launcher.set_query("open"), NavEffect::None);
    assert_eq!(launcher.handle(NavKey::Char('\n')), NavEffect::None);
    assert_eq!(launcher.query(), "open", "control chars never enter the query");
    assert_eq!(launcher.handle(NavKey::Char('\u{8}')), NavEffect::None);
}

#[test]
fn escape_clears_query_first_then_hides() {
    let mut launcher = input(3);
    launcher.handle(NavKey::Char('f'));
    launcher.handle(NavKey::Char('i'));
    launcher.handle(NavKey::Down);
    assert_eq!(launcher.selected(), 1);
    assert_eq!(launcher.query(), "fi");

    assert_eq!(launcher.handle(NavKey::Escape), NavEffect::ClearQuery);
    assert_eq!(launcher.query(), "");
    assert_eq!(launcher.selected(), 0);
    assert!(launcher.is_visible(), "stage 1 must not hide the launcher");

    assert_eq!(launcher.handle(NavKey::Escape), NavEffect::Hide);
    assert!(!launcher.is_visible());
    for key in [
        NavKey::Down,
        NavKey::Enter,
        NavKey::Escape,
        NavKey::Char('x'),
        NavKey::CmdK,
    ] {
        assert_eq!(launcher.handle(key), NavEffect::None, "{key:?} on hidden");
    }
    assert_eq!(
        launcher.handle_key("Named(ArrowDown)", KeyModifiers::default()),
        NavEffect::None
    );

    launcher.show();
    assert!(launcher.is_visible());
    assert_eq!(launcher.query(), "");
    assert_eq!(launcher.selected(), 0);
    assert_eq!(launcher.handle(NavKey::Escape), NavEffect::Hide, "no query -> immediate hide");

    launcher.show();
    assert_eq!(launcher.set_query("abc"), NavEffect::Select(0));
    launcher.hide();
    assert_eq!(launcher.set_query("z"), NavEffect::None);
    assert_eq!(launcher.set_result_count(9), NavEffect::None);
    assert_eq!(launcher.query(), "abc", "hidden launcher ignores host edits too");
}

#[test]
fn enter_opens_the_highlighted_index() {
    let mut launcher = input(4);
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(1));
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(2));
    assert_eq!(launcher.handle(NavKey::Enter), NavEffect::Open(2));
    assert_eq!(launcher.selected(), 2, "opening does not mutate the selection");
    assert!(launcher.is_visible(), "close-after-open is the host's decision");

    let mut empty = input(0);
    assert_eq!(empty.handle(NavKey::Enter), NavEffect::None);
    empty.set_result_count(2);
    assert_eq!(empty.handle(NavKey::Char('q')), NavEffect::Select(0));
    assert_eq!(empty.handle(NavKey::Enter), NavEffect::Open(0));
    assert_eq!(empty.handle(NavKey::Escape), NavEffect::ClearQuery);
    assert_eq!(empty.handle(NavKey::Enter), NavEffect::Open(0));
}

#[test]
fn ctrl_np_and_vim_keys_are_equivalent() {
    let down_keys = [NavKey::Down, NavKey::CtrlN, NavKey::CtrlJ, NavKey::Tab];
    let up_keys = [NavKey::Up, NavKey::CtrlP, NavKey::CtrlK];

    for &key in &down_keys {
        let mut launcher = input(3).with_edge_behavior(EdgeBehavior::Clamp);
        assert_eq!(launcher.handle(key), NavEffect::Select(1), "{key:?}");
        assert_eq!(launcher.handle(key), NavEffect::Select(2), "{key:?}");
        assert_eq!(launcher.handle(key), NavEffect::None, "{key:?}");
        assert_eq!(launcher.selected(), 2);
    }
    for &key in &up_keys {
        let mut launcher = input(3).with_edge_behavior(EdgeBehavior::Clamp);
        assert_eq!(launcher.handle(NavKey::End), NavEffect::Select(2));
        assert_eq!(launcher.handle(key), NavEffect::Select(1), "{key:?}");
        assert_eq!(launcher.handle(key), NavEffect::Select(0), "{key:?}");
        assert_eq!(launcher.handle(key), NavEffect::None, "{key:?}");
        assert_eq!(launcher.selected(), 0);
    }

    // Same claim through the raw host-key decoder, not just the enum variants.
    let mut arrow = input(5);
    let mut ctrl = input(5);
    let mut vim = input(5);
    let plain = KeyModifiers::default();
    let mut arrow_trace = Vec::new();
    let mut ctrl_trace = Vec::new();
    let mut vim_trace = Vec::new();
    for _ in 0..3 {
        arrow_trace.push(arrow.handle_key("Named(ArrowDown)", plain));
        ctrl_trace.push(ctrl.handle_key("n", KeyModifiers::ctrl()));
        vim_trace.push(vim.handle_key("j", KeyModifiers::ctrl()));
    }
    assert_eq!(
        arrow_trace,
        vec![NavEffect::Select(1), NavEffect::Select(2), NavEffect::Select(3)]
    );
    assert_eq!(arrow_trace, ctrl_trace);
    assert_eq!(ctrl_trace, vim_trace);
    assert_eq!(arrow, ctrl);
    assert_eq!(ctrl, vim);
    assert_eq!(arrow.selected(), 3);
}

#[test]
fn home_end_and_page_jumps_use_page_size() {
    let mut pager = input(20)
        .with_page_size(4)
        .with_edge_behavior(EdgeBehavior::Clamp);
    assert_eq!(pager.page_size(), 4);
    assert_eq!(pager.handle(NavKey::End), NavEffect::Select(19));
    assert_eq!(pager.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(pager.handle(NavKey::Tab), NavEffect::Select(1));
    assert_eq!(pager.handle(NavKey::PageDown), NavEffect::Select(5));
    assert_eq!(pager.handle(NavKey::PageUp), NavEffect::Select(1));
    assert_eq!(pager.handle(NavKey::End), NavEffect::Select(19));
    assert_eq!(pager.handle(NavKey::PageDown), NavEffect::None);
    assert_eq!(pager.selected(), 19);

    let mut wrapping = input(20).with_page_size(4);
    assert_eq!(wrapping.handle(NavKey::End), NavEffect::Select(19));
    assert_eq!(wrapping.handle(NavKey::PageDown), NavEffect::Select(3));
    assert_eq!(wrapping.handle(NavKey::PageUp), NavEffect::Select(19));

    wrapping.set_page_size(0);
    assert_eq!(wrapping.page_size(), 1, "page size zero is normalised to one");
    assert_eq!(wrapping.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(wrapping.handle(NavKey::PageDown), NavEffect::Select(1));
    assert_eq!(wrapping.handle(NavKey::PageUp), NavEffect::Select(0));
}

#[test]
fn result_count_changes_never_leave_a_stale_index() {
    let mut launcher = input(0).with_edge_behavior(EdgeBehavior::Clamp);
    for key in [
        NavKey::Up,
        NavKey::Down,
        NavKey::Home,
        NavKey::End,
        NavKey::Tab,
        NavKey::PageUp,
        NavKey::PageDown,
        NavKey::Enter,
    ] {
        assert_eq!(launcher.handle(key), NavEffect::None, "{key:?}");
    }
    assert_eq!(launcher.selected(), 0);

    assert_eq!(
        launcher.set_result_count(6),
        NavEffect::None,
        "growing into a valid index 0 changes no state"
    );
    for expected in 1..6 {
        assert_eq!(launcher.handle(NavKey::Down), NavEffect::Select(expected));
    }
    assert_eq!(launcher.selected(), 5);
    assert_eq!(launcher.set_result_count(2), NavEffect::Select(1));
    assert_eq!(launcher.set_result_count(0), NavEffect::Select(0));
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::None);
    assert_eq!(
        launcher.set_result_count(1000),
        NavEffect::None,
        "growing a count under a valid selection changes nothing"
    );
    assert_eq!(launcher.handle(NavKey::End), NavEffect::Select(999));
    assert_eq!(launcher.set_result_count(3), NavEffect::Select(2));
    assert_eq!(launcher.selected(), 2);
    assert_eq!(launcher.set_result_count(3), NavEffect::None);
    assert_eq!(launcher.handle(NavKey::Down), NavEffect::None);
    assert_eq!(launcher.handle(NavKey::Enter), NavEffect::Open(2));
}

#[test]
fn huge_counts_and_page_sizes_stay_in_range() {
    let mut huge = input(usize::MAX).with_page_size(usize::MAX);
    assert_eq!(huge.handle(NavKey::End), NavEffect::Select(usize::MAX - 1));
    assert_eq!(
        huge.handle(NavKey::PageDown),
        NavEffect::None,
        "a full-page wrap lands on the same row; no i64 wraparound"
    );
    assert_eq!(huge.handle(NavKey::Home), NavEffect::Select(0));
    assert_eq!(huge.handle(NavKey::PageUp), NavEffect::None);
    assert_eq!(huge.handle(NavKey::Up), NavEffect::Select(usize::MAX - 1));

    let mut filled = input(2);
    assert_eq!(filled.set_result_count(usize::MAX), NavEffect::None);
    assert_eq!(filled.handle(NavKey::End), NavEffect::Select(usize::MAX - 1));
    assert_eq!(filled.set_result_count(1), NavEffect::Select(0));
}

#[test]
fn host_key_decoding_and_cmd_k_reset() {
    let plain = KeyModifiers::default();
    let mut launcher = input(5).with_page_size(2);
    assert_eq!(
        launcher.handle_key("Named(ArrowDown)", plain),
        NavEffect::Select(1)
    );
    assert_eq!(
        launcher.handle_key("n", KeyModifiers::ctrl()),
        NavEffect::Select(2)
    );
    assert_eq!(
        launcher.handle_key("Named(PageUp)", plain),
        NavEffect::Select(0)
    );
    launcher.handle_key("q", plain);
    assert_eq!(launcher.query(), "q");
    assert_eq!(
        launcher.handle_key(
            "k",
            KeyModifiers {
                super_key: true,
                ..plain
            }
        ),
        NavEffect::ClearQuery
    );
    assert_eq!(launcher.query(), "");
    assert_eq!(launcher.selected(), 0);
    assert_eq!(
        launcher.handle(NavKey::CmdK),
        NavEffect::ClearQuery,
        "focus-search always reports the reset, even on an empty query"
    );

    assert_eq!(launcher.handle_key("ArrowLeft", plain), NavEffect::None);
    assert_eq!(launcher.handle_key("Named(F5)", plain), NavEffect::None);
    assert_eq!(
        launcher.handle_key(
            "k",
            KeyModifiers {
                control: true,
                super_key: true,
                ..plain
            }
        ),
        NavEffect::None
    );
    assert_eq!(
        launcher.handle_key(
            "k",
            KeyModifiers {
                control: true,
                shift: true,
                ..plain
            }
        ),
        NavEffect::None
    );
    assert_eq!(
        launcher.handle_key(
            "a",
            KeyModifiers {
                alt: true,
                ..plain
            }
        ),
        NavEffect::None
    );

    assert_eq!(NavKey::from_key("Named(Escape)", plain), Some(NavKey::Escape));
    assert_eq!(
        NavKey::from_key("Named(Enter)", KeyModifiers::shift()),
        Some(NavKey::Enter)
    );
    assert_eq!(NavKey::from_key("A", plain), Some(NavKey::Char('A')));
    assert_eq!(NavKey::from_key("Named(Tab)", plain), Some(NavKey::Tab));
    assert_eq!(NavKey::from_key("Named(Home)", plain), Some(NavKey::Home));
    assert_eq!(
        NavKey::from_key("Named(Backspace)", plain),
        Some(NavKey::Backspace)
    );
    assert_eq!(NavKey::from_key("Named(Next)", plain), Some(NavKey::PageDown));
    assert_eq!(NavKey::from_key("p", KeyModifiers::ctrl()), Some(NavKey::CtrlP));
    assert_eq!(
        NavKey::from_key(
            "K",
            KeyModifiers {
                super_key: true,
                ..plain
            }
        ),
        Some(NavKey::CmdK)
    );
}

#[test]
fn identical_key_streams_produce_identical_traces() {
    let stream = [
        NavKey::Down,
        NavKey::Down,
        NavKey::Char('s'),
        NavKey::End,
        NavKey::PageDown,
        NavKey::Char('e'),
        NavKey::Backspace,
        NavKey::Up,
        NavKey::Escape,
        NavKey::Escape,
    ];
    let mut first = input(9).with_page_size(3);
    let mut second = input(9).with_page_size(3);
    let mut first_trace = Vec::new();
    let mut second_trace = Vec::new();
    for &key in &stream {
        first_trace.push(first.handle(key));
        second_trace.push(second.handle(key));
    }
    assert_eq!(first_trace, second_trace);
    assert_eq!(first, second);
}
