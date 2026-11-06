use ame_ui::{
    app::{App, Viewport},
    testing::UiTestHarness,
    view::{Button, PortalPlacement, View},
};

struct ClippedAnchorApp;

impl App for ClippedAnchorApp {
    fn view(&mut self) -> View {
        View::VStack(vec![
            View::ScrollView {
                height: 32,
                follow_bottom: false,
                scroll_to: None,
                id: None,
                children: vec![View::Button(Button("Anchor".to_owned())).portal_anchor("menu")],
            },
            View::portal(
                "menu",
                PortalPlacement::Above,
                View::Button(Button("Popup".to_owned())).frame(Some(140), Some(48)),
            ),
        ])
    }
}

#[test]
fn portal_flips_to_fit_and_is_hit_tested_outside_its_scroll_ancestor_clip() {
    let mut harness = UiTestHarness::new(
        ClippedAnchorApp,
        Viewport {
            width: 320,
            height: 220,
        },
    )
    .unwrap();
    let anchor = harness
        .button_bounds(harness.find_button("Anchor").unwrap())
        .unwrap();
    let popup_id = harness.find_button("Popup").unwrap();
    let popup = harness.button_bounds(popup_id).unwrap();

    assert!(
        popup[1] >= 28.0 + 32.0 - 0.1,
        "anchor={anchor:?}, popup={popup:?}"
    );
    assert!(
        popup[1] + popup[3] > 28.0 + 32.0,
        "popup should extend beyond the scroll viewport: {popup:?}"
    );
    assert!(
        popup[1] + popup[3] <= 220.0,
        "popup should remain inside the window: {popup:?}"
    );
    assert!(harness.click_button(popup_id).unwrap());
}

#[test]
fn tree_validation_rejects_portals_with_missing_or_duplicate_anchors() {
    let missing = View::VStack(vec![View::portal(
        "missing",
        PortalPlacement::Below,
        View::Text("Popup".to_owned()),
    )])
    .build();
    let Err(missing) = missing else {
        panic!("missing portal anchor should be rejected");
    };
    assert!(missing.to_string().contains("missing anchor"));

    let duplicate = View::VStack(vec![
        View::Text("one".to_owned()).portal_anchor("same"),
        View::Text("two".to_owned()).portal_anchor("same"),
    ])
    .build();
    let Err(duplicate) = duplicate else {
        panic!("duplicate portal anchor should be rejected");
    };
    assert!(duplicate.to_string().contains("duplicate portal anchor"));
}
