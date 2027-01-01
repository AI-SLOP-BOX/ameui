/// REQ-711: `theme { ... }` can retarget the selection tint and the focus ring,
/// so a monochrome or cinema-dark app stops showing the default azure accent
/// ring on sliders, text fields, and focus outlines. The accent token already
/// existed; these two were the missing half of "control the accent family from
/// `.ame`".
#[test]
fn theme_block_overrides_selection_and_focus_ring() {
    let source = r##"
app ThemeTokens {
  theme {
    mode: dark;
    accent: "#E98245";
    selection: "#00FF00";
    focus_ring: "#FF0000";
  }
  window { title: "Theme tokens" size: 320, 200 min_size: 160, 100 }
  view { Text("Hello") }
}
"##;
    let rt = crate::lang::compile("theme_tokens.ame", source).expect("compiles");
    let theme = rt.theme;

    assert_eq!(
        theme.focus_ring,
        vello::peniko::Color::from_rgb8(255, 0, 0),
        "focus_ring must take the literal token, not the accent-derived hover"
    );
    let selection = theme.selection.to_rgba8();
    assert_eq!(
        (selection.r, selection.g, selection.b),
        (0, 255, 0),
        "selection keeps the token hue"
    );
    assert_eq!(selection.a, 70, "selection stays a 70/255 tint");
    // `accent` still derives the hover/pressed/selection family around it.
    assert_eq!(theme.accent, vello::peniko::Color::from_rgb8(233, 130, 69));
    assert_ne!(theme.accent_hover, theme.accent);
}

/// A light theme that only flips `focus_ring` must leave the shipped palette
/// otherwise intact, so existing screens do not shift.
#[test]
fn theme_block_without_selection_tokens_keeps_the_shipped_palette() {
    let source = r##"
app ThemeDefaults {
  theme { mode: light; focus_ring: "#111318"; }
  window { title: "Theme defaults" size: 320, 200 min_size: 160, 100 }
  view { Text("Hello") }
}
"##;
    let rt = crate::lang::compile("theme_defaults.ame", source).expect("compiles");
    let shipped = crate::theme::Theme::light();
    assert_eq!(rt.theme.selection, shipped.selection);
    assert_eq!(rt.theme.accent, shipped.accent);
    assert_eq!(
        rt.theme.focus_ring,
        vello::peniko::Color::from_rgb8(0x11, 0x13, 0x18)
    );
}

/// Unknown tokens still fail loudly instead of being silently ignored.
#[test]
fn unknown_theme_token_is_rejected() {
    let source = r##"
app BadTheme {
  theme { mode: dark; selection_tint: "#00FF00"; }
  window { title: "Bad" size: 320, 200 min_size: 160, 100 }
  view { Text("Hello") }
}
"##;
    let error = crate::lang::compile("bad_theme.ame", source).expect_err("must be rejected");
    assert!(
        error.to_string().contains("selection_tint"),
        "diagnostic should name the offending token: {error}"
    );
}

/// `with_accent` derives hover/pressed with a flat +22/-25 step, which
/// saturates on a bright accent. An app can pin the real ramp instead; the
/// tokens are applied in declaration order, so `accent` comes first.
#[test]
fn theme_block_can_pin_the_accent_ramp() {
    let source = r##"
app AccentRamp {
  theme {
    mode: light;
    accent: "#E98245";
    accent_hover: "#F2A46F";
    accent_pressed: "#C96A31";
    accent_text: "#14181C";
  }
  window { title: "Ramp" size: 320, 200 min_size: 160, 100 }
  view { Text("Hello") }
}
"##;
    let rt = crate::lang::compile("accent_ramp.ame", source).expect("compiles");
    let theme = rt.theme;
    assert_eq!(
        theme.accent,
        vello::peniko::Color::from_rgb8(0xE9, 0x82, 0x45)
    );
    assert_eq!(
        theme.accent_hover,
        vello::peniko::Color::from_rgb8(0xF2, 0xA4, 0x6F),
        "hover must take the pinned token, not the derived +22 step"
    );
    assert_eq!(
        theme.accent_pressed,
        vello::peniko::Color::from_rgb8(0xC9, 0x6A, 0x31)
    );
    assert_eq!(
        theme.accent_text,
        vello::peniko::Color::from_rgb8(0x14, 0x18, 0x1C),
        "bright accents need dark label ink"
    );
}

/// Density scales the default radii/padding, but an explicit numeric token in
/// the same block must keep its literal value no matter where `density` is
/// declared relative to it.
#[test]
fn theme_block_explicit_radii_are_independent_of_density_declaration_order() {
    let source = |body: &str| {
        format!(
            r##"
app DensityOrder {{
  theme {{ {body} }}
  window {{ title: "Density order" size: 320, 200 min_size: 160, 100 }}
  view {{ Text("Hello") }}
}}
"##
        )
    };
    let radius_first = crate::lang::compile(
        "density_radius_first.ame",
        &source("mode: dark; panel_radius: 24; density: compact;"),
    )
    .expect("compiles");
    let density_first = crate::lang::compile(
        "density_first.ame",
        &source("mode: dark; density: compact; panel_radius: 24;"),
    )
    .expect("compiles");
    assert_eq!(radius_first.theme.panel_radius, 24.0);
    assert_eq!(density_first.theme.panel_radius, 24.0);
    assert_eq!(
        radius_first.theme.control_radius,
        density_first.theme.control_radius,
        "unoverridden radii still follow density identically in both orders"
    );
    assert_eq!(
        radius_first.theme.panel_padding_x,
        density_first.theme.panel_padding_x
    );
}
