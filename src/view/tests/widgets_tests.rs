use super::ButtonView;

#[test]
fn shortcut_hint_works_in_either_call_order() {
    let a = ButtonView::new("SENDS")
        .tooltip("Toggle sends")
        .shortcut_hint("Ctrl+Alt+Shift+1");
    assert_eq!(
        a.tooltip.as_deref(),
        Some("Toggle sends  (Ctrl+Alt+Shift+1)")
    );
    assert_eq!(a.shortcut_hint.as_deref(), Some("Ctrl+Alt+Shift+1"));

    let b = ButtonView::new("SENDS")
        .shortcut_hint("Ctrl+Alt+Shift+1")
        .tooltip("Toggle sends");
    assert_eq!(
        b.tooltip.as_deref(),
        Some("Toggle sends  (Ctrl+Alt+Shift+1)")
    );

    let c = ButtonView::new("SENDS").shortcut_hint("  Ctrl+1  ");
    assert_eq!(c.tooltip.as_deref(), Some("Ctrl+1"));

    let d = ButtonView::new("SENDS")
        .tooltip("Only tip")
        .shortcut_hint("   ");
    assert_eq!(d.tooltip.as_deref(), Some("Only tip"));
    assert_eq!(d.shortcut_hint, None);
}

#[test]
fn keycap_view_splits_chords_and_builds_static_accessible_view() {
    use super::{KeycapView, View};

    assert_eq!(
        KeycapView::split_chord("Ctrl+Alt+Shift+1"),
        vec!["Ctrl", "Alt", "Shift", "1"]
    );
    assert_eq!(KeycapView::split_chord("  Cmd + K  "), vec!["Cmd", "K"]);
    assert!(KeycapView::split_chord("   ").is_empty());

    let view: View = KeycapView::new("Ctrl+K").into();
    match view {
        View::Accessible { properties, child } => {
            assert_eq!(properties.name.as_deref(), Some("Shortcut: Ctrl+K"));
            assert!(matches!(*child, View::HStack(ref items) if items.len() == 2));
        }
        other => panic!(
            "expected Accessible wrapper, got variant {:?}",
            std::mem::discriminant(&other)
        ),
    }

    let single = KeycapView::new("Esc")
        .accessibility_name("Close dialog")
        .into_view();
    match single {
        View::Accessible { properties, child } => {
            assert_eq!(properties.name.as_deref(), Some("Close dialog"));
            assert!(matches!(
                *child,
                View::CardStyled {
                    hover_strength: Some(0.0),
                    hover_elevation: Some(0.0),
                    ..
                }
            ));
        }
        other => panic!(
            "expected Accessible single keycap, got variant {:?}",
            std::mem::discriminant(&other)
        ),
    }
}
