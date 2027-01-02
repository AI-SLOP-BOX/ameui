use super::*;

#[test]
fn dark_and_light_themes_distinguish_unfocused_title_bar() {
    for theme in [Theme::dark(), Theme::light()] {
        let focused = theme.title_bar_style(true);
        let unfocused = theme.title_bar_style(false);
        assert!(focused.is_focused);
        assert!(!unfocused.is_focused);
        assert_ne!(focused.background, unfocused.background);
        assert_ne!(focused.foreground, unfocused.foreground);
    }
}
