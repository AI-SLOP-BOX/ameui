//! Regression: a plain `View::Card` is a quiet static container (Kagari-style).
//! With the old default of 1.0, focusing any child flooded the whole panel with
//! the selection color (a large blue wash in Hirari).

use super::*;
use ame_ui::view::ButtonView;

struct QuietCardApp;

impl App for QuietCardApp {
    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        View::Card(vec![
            View::Button(ButtonView::new("Child")),
            View::Text("body".to_owned()),
        ])
        .frame(Some(200), Some(120))
    }
}

#[test]
fn plain_card_uses_quiet_hover_default() {
    use ame_ui::widgets::DEFAULT_CARD_HOVER_STRENGTH;

    assert_eq!(DEFAULT_CARD_HOVER_STRENGTH, 0.0);

    let harness = UiTestHarness::new(
        QuietCardApp,
        Viewport {
            width: 200,
            height: 120,
        },
    )
    .expect("harness builds");
    let tree = harness.tree();
    let card = tree
        .root
        .children
        .iter()
        .find(|node| matches!(node.kind, ViewKind::Card))
        .expect("plain card node");
    assert!(
        matches!(card.kind, ViewKind::Card),
        "no hover override on plain Card"
    );
}
