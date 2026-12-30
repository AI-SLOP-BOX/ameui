use super::*;

fn surface_soft_shadow(source: &str) -> crate::view::SoftShadowSpec {
    let runtime = compile("surface_shadow.ame", source).expect("Surface shadow compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_shadow(node: &crate::view::ViewNode) -> Option<crate::view::SoftShadowSpec> {
        if let crate::view::ViewKind::CardStyled {
            shadows: Some(effects),
            ..
        } = &node.kind
            && let Some(soft) = &effects.soft
        {
            return Some(soft.clone());
        }
        node.children.iter().find_map(find_shadow)
    }
    find_shadow(&tree.root).expect("Surface lowers a soft shadow")
}

#[test]
fn surface_shadow_modifier_lowers_configured_soft_shadow() {
    let source = r##"
app SurfaceShadowProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Surface(padding: 8) {
      Text("probe")
    }.shadow(blur: 24, y: 6, alpha: 0.25)
  }
}
"##;
    let spec = surface_soft_shadow(source);
    assert_eq!(spec.key_offset, [0.0, 6.0]);
    assert_eq!(spec.key_blur, 12.0);
    assert_eq!(spec.key_alpha, 51);
    assert_eq!(spec.ambient_blur, 24.0);
    assert_eq!(spec.ambient_alpha, 32);
}

#[test]
fn surface_shadow_modifier_defaults_and_elevation_shorthand() {
    let source = r#"
app SurfaceShadowDefaultProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    VStack(spacing: 0) {
      Surface() { Text("a") }.shadow()
      Surface() { Text("b") }.shadow(8)
    }
  }
}
"#;
    let runtime = compile("surface_shadow_defaults.ame", source).expect("defaults compile");
    let tree = runtime.view_tree().expect("tree lowers");
    let mut shadows = Vec::new();
    fn collect(node: &crate::view::ViewNode, out: &mut Vec<crate::view::SoftShadowSpec>) {
        if let crate::view::ViewKind::CardStyled {
            shadows: Some(effects),
            ..
        } = &node.kind
            && let Some(soft) = &effects.soft
        {
            out.push(soft.clone());
        }
        for child in &node.children {
            collect(child, out);
        }
    }
    collect(&tree.root, &mut shadows);
    assert_eq!(shadows.len(), 2, "both surfaces carry a soft shadow");
    assert_eq!(shadows[0].key_offset, [0.0, 6.0]);
    assert_eq!(shadows[0].key_blur, 12.0);
    assert_eq!(shadows[0].ambient_blur, 24.0);
    assert_eq!(shadows[0].key_alpha, 51);
    assert_eq!(shadows[0].ambient_alpha, 32);
    assert_eq!(shadows[1].key_offset, [0.0, 6.0]);
    assert_eq!(shadows[1].key_blur, 12.0);
    assert_eq!(shadows[1].ambient_blur, 24.0);
    assert_eq!(shadows[1].key_alpha, 41);
    assert_eq!(shadows[1].ambient_alpha, 25);
}

#[test]
fn surface_shadow_modifier_rejects_invalid_options() {
    for (source, expected) in [
        (
            r##"app BadShadow {
  window { title: "Bad" size: 320, 240 min_size: 240, 160 }
  view { Surface { Text("x") }.shadow(blur: 256) }
}"##,
            "shadow blur",
        ),
        (
            r##"app BadShadow {
  window { title: "Bad" size: 320, 240 min_size: 240, 160 }
  view { Surface { Text("x") }.shadow(alpha: 2.0) }
}"##,
            "shadow alpha",
        ),
        (
            r##"app BadShadow {
  window { title: "Bad" size: 320, 240 min_size: 240, 160 }
  view { Surface { Text("x") }.shadow(spread: 4) }
}"##,
            "unknown shadow option",
        ),
    ] {
        let error = compile("bad_surface_shadow.ame", source).expect_err("must reject");
        assert!(
            error.to_string().contains(expected),
            "expected `{expected}` in `{error}`"
        );
    }
}
