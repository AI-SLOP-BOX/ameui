use super::*;

fn find_node<'a>(
    node: &'a crate::view::ViewNode,
    predicate: &impl Fn(&crate::view::ViewNode) -> bool,
) -> Option<&'a crate::view::ViewNode> {
    if predicate(node) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, predicate))
}

#[test]
fn surface_on_tap_and_per_corner_radius_and_textfield_borderless_and_image_fill_compile() {
    let source = r##"
app RemainingFeaturesProbe {
  window { title: "Remaining" size: 400, 300 min_size: 300, 200 }
  bind email: String = "";
  action tapped;
  action changed;
  view {
    VStack(spacing: 8) {
      Surface(radius_top_left: 16, radius_bottom_right: 8, border: false, on_tap: tapped) {
        Text("Tap me")
      }
      TextField(email, "Search", action: changed, border: false, autofocus: true)
      Image("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAFgwJ/lpQ5SAAAAABJRU5ErkJggg==", fit: cover, radius: 12)
    }
  }
}
"##;
    let runtime = compile("remaining_features.ame", source).expect("features compile");
    let tree = runtime.view_tree().expect("view tree builds");
    let hit = find_node(&tree.root, &|node| {
        matches!(
            node.kind,
            crate::view::ViewKind::AccessibleHitArea {
                action_id: Some(ref action),
                ..
            } if action == "tapped"
        )
    })
    .expect("Surface on_tap wraps the card in a tap target");
    assert!(matches!(
        find_node(hit, &|node| matches!(
            node.kind,
            crate::view::ViewKind::CardStyled {
                corner_radii: Some([16.0, 0.0, 8.0, 0.0]),
                border: Some(false),
                ..
            }
        )),
        Some(_)
    ));
    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::TextField {
            borderless: true,
            autofocus: true,
            ..
        }
    ))
    .is_some());
    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::Image {
            width: 0,
            height: 0,
            fit: crate::view::ImageFit::Cover,
            corner_radius: Some(12.0),
            ..
        }
    ))
    .is_some());
}

#[test]
fn deck_switcher_parses_config_and_actions() {
    let source = r#"
app DeckSwitcherProbe {
  window { title: "Deck" size: 400, 700 min_size: 320, 480 }
  action close_tab;
  action page_changed;
  view {
    DeckSwitcher(card_width: 280, card_height: 360, spacing: 32, header: true, dismiss_action: close_tab, change_action: page_changed) {
      Card { Text("Home") }
      Card { Text("Docs") }
    }
  }
}
"#;
    let runtime = compile("deck_switcher.ame", source).expect("DeckSwitcher compiles");
    let tree = runtime.view_tree().expect("view tree builds");
    let deck = find_node(&tree.root, &|node| {
        matches!(node.kind, crate::view::ViewKind::DeckSwitcher { .. })
    })
    .expect("DeckSwitcher lowers");
    assert!(matches!(
        &deck.kind,
        crate::view::ViewKind::DeckSwitcher {
            config,
            header: true,
            dismiss_action: Some(close),
            change_action: Some(change),
        } if config.card_width == 280.0
            && config.card_height == 360.0
            && config.stack_offset == 32.0
            && close == "close_tab"
            && change == "page_changed"
    ));
    assert_eq!(deck.children.len(), 2);
}

#[test]
fn mobile_environment_tokens_and_new_widgets_compile() {
    let source = r##"
app MobileFeaturesProbe {
  window { title: "Mobile" size: 412, 915 min_size: 320, 480 }
  state sheet_open: Bool = true;
  action close_sheet;
  view {
    ZStack {
      Text("dark={is_dark} top={safe_area_top} bottom={safe_area_bottom} ime={ime_height}")
      AutoHide {
        Icon("refresh", 20, color: "#FF8800", spin: true)
      }
      BottomSheet(is_open: sheet_open, on_close: close_sheet) {
        base: Text("Base")
        content: Text("Sheet")
      }
      NativeSurface("webview")
      Bitmap("tab-thumb", 1, 120, 80, fit: cover)
    }
  }
}
"##;
    let runtime = compile("mobile_features.ame", source).expect("mobile features compile");
    let tree = runtime.view_tree().expect("view tree builds");
    assert!(find_node(&tree.root, &|node| matches!(node.kind, crate::view::ViewKind::AutoHide)).is_some());
    assert!(find_node(&tree.root, &|node| matches!(node.kind, crate::view::ViewKind::Spin { duration_ms: 1000 })).is_some());
    assert!(find_node(&tree.root, &|node| matches!(node.kind, crate::view::ViewKind::NativeSurface { .. })).is_some());
    assert!(find_node(&tree.root, &|node| matches!(node.kind, crate::view::ViewKind::BottomSheetPanel { .. })).is_some());
    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::AssetImage { width: 120, height: 80, .. }
    ))
    .is_some());
    let has_tokens = find_node(&tree.root, &|node| match &node.kind {
        crate::view::ViewKind::Text(text) => {
            text.contains("dark=false")
                && text.contains("top=0")
                && text.contains("bottom=0")
                && text.contains("ime=0")
        }
        _ => false,
    })
    .is_some();
    assert!(has_tokens, "environment tokens should lower into text");
}

#[test]
fn register_bitmap_accepts_rgba_pixels() {
    let source = r#"
app BitmapProbe {
  window { title: "Bitmap" size: 320, 200 min_size: 200, 120 }
  view { Text("bitmap") }
}
"#;
    let mut runtime = compile("bitmap_probe.ame", source).expect("compile");
    let pixels = [255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    runtime
        .register_bitmap("thumb", 1, 2, 2, &pixels)
        .expect("registers RGBA bitmap");
    assert!(runtime.assets.get(&crate::asset::AssetKey::new("thumb", 1).unwrap()).is_some());
    runtime
        .register_bitmap("thumb", 2, 2, 2, &pixels[..3])
        .expect_err("rejects short pixel buffers");
}

#[test]
fn native_menu_labels_relocalize_with_active_locale_binding() {
    let source = r#"
app MenuLocaleProbe {
  window { title: "Menu locale" size: 360, 200 min_size: 240, 120 }
  bind locale: String = "en";
  action save;
  translations(locale: locale, fallback: "en") {
    locale "en" { save: "Save"; }
    locale "ja" { save: "保存"; }
  }
  menu "File" {
    item "{t.save}" action save;
  }
  view { Text("menu") }
}
"#;
    let mut runtime = compile("menu_locale.ame", source).expect("compiles");
    use crate::app::App as _;
    let before = runtime.native_menus();
    assert_eq!(before[0].title, "File");
    assert_eq!(before[0].items[0].label, "Save");
    runtime
        .set_binding("locale", crate::lang::Value::String("ja".to_owned()))
        .expect("locale binding");
    let after = runtime.native_menus();
    assert_eq!(after[0].title, "File");
    assert_eq!(after[0].items[0].label, "保存");
}
