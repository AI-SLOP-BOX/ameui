
#[test]
fn title_bar_style_reflects_window_focus_state() {
    let focused = crate::theme::Theme::dark().title_bar_style(true);
    let unfocused = crate::theme::Theme::dark().title_bar_style(false);
    assert!(focused.is_focused);
    assert!(!unfocused.is_focused);
    assert_ne!(focused.background, unfocused.background);
    assert_ne!(focused.foreground, unfocused.foreground);
}
