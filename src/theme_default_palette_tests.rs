use super::*;

/// REQ-528 + Linear-derived neutral ladders: dark is a tinted near-black
/// ladder and light is its inverse-token near-white counterpart, both with
/// the modern azure-blue primary accent. Brand oranges remain available
/// via `orange_soft()` and `.with_accent(...)`, so this only pins the
/// shipped defaults.
#[test]
fn default_themes_use_tinted_surfaces_and_modern_accent() {
    for theme in [Theme::dark(), Theme::light()] {
        assert!(theme.accent != theme.background);
        assert!(theme.surface != theme.accent);
        assert!(theme.accent_text != theme.accent);
    }

    let dark = Theme::dark();
    assert_eq!(dark.background, Color::from_rgb8(13, 17, 22));
    assert_eq!(dark.surface, Color::from_rgb8(26, 30, 37));
    assert_eq!(dark.surface_border, Color::from_rgba8(255, 255, 255, 33));
    assert_eq!(dark.text, Color::from_rgb8(230, 232, 236));
    assert_eq!(dark.secondary_text, Color::from_rgb8(155, 161, 169));
    assert_eq!(dark.accent, Color::from_rgb8(2, 165, 231));
    assert_eq!(dark.accent_text, Color::from_rgb8(6, 19, 28));
    assert_eq!(Theme::light().accent, Color::from_rgb8(2, 119, 181));
    assert_eq!(Theme::light().background, Color::from_rgb8(248, 249, 250));
    assert_eq!(Theme::light().surface, Color::from_rgb8(255, 255, 255));
    assert_eq!(
        Theme::light().surface_border,
        Color::from_rgba8(0, 0, 0, 23)
    );
    assert_eq!(Theme::light().input_border, Color::from_rgba8(0, 0, 0, 48));
    assert_eq!(dark.input_border, Color::from_rgba8(255, 255, 255, 64));
    assert_eq!(dark.panel_radius, 14.0);
    assert_eq!(dark.control_radius, 8.0);
    assert_eq!(dark.input_radius, 8.0);
    assert_eq!(Theme::orange_soft().accent, Color::from_rgb8(245, 130, 68));
}

#[test]
fn light_and_dark_share_layout_metrics() {
    let light = Theme::light();
    let dark = Theme::dark();
    assert_eq!(light.panel_padding_x, dark.panel_padding_x);
    assert_eq!(light.panel_padding_y, dark.panel_padding_y);
    assert_eq!(light.panel_radius, dark.panel_radius);
    assert_eq!(light.control_radius, dark.control_radius);
    assert_eq!(light.input_radius, dark.input_radius);
}

fn rgb_f32(color: Color) -> [f32; 3] {
    let [r, g, b, _] = color.to_rgba8().to_u8_array();
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    ]
}

fn contrast(a: Color, b: Color) -> f64 {
    crate::oklch::contrast_ratio(rgb_f32(a), rgb_f32(b))
}

fn builtin_themes() -> [(&'static str, Theme); 3] {
    [
        ("dark", Theme::dark()),
        ("light", Theme::light()),
        ("orange_soft", Theme::orange_soft()),
    ]
}

fn composite(overlay: Color, backdrop: Color) -> Color {
    let fg = overlay.to_rgba8();
    let bg = backdrop.to_rgba8();
    let alpha = f64::from(fg.a) / 255.0;
    let mix = |f: u8, b: u8| -> u8 {
        (f64::from(f) * alpha + f64::from(b) * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::from_rgb8(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
}

#[test]
fn default_primary_button_text_meets_aa_in_every_state() {
    for (name, theme) in builtin_themes() {
        for (state, background) in [
            ("rest", theme.accent),
            ("hover", theme.accent_hover),
            ("pressed", theme.accent_pressed),
        ] {
            let ratio = contrast(theme.accent_text, background);
            assert!(
                ratio >= 4.5,
                "{name} accent_text on {state} accent must meet AA: {ratio:.2}"
            );
        }
    }
}

#[test]
fn secondary_button_separates_from_surface() {
    for (name, theme) in builtin_themes() {
        let rest = contrast(theme.secondary_button, theme.surface);
        let hover = contrast(theme.secondary_button_hover, theme.surface);
        let pressed = contrast(theme.secondary_button_pressed, theme.surface);
        assert!(rest >= 1.3, "{name} secondary button vs surface: {rest:.2}");
        assert!(
            hover > rest,
            "{name} hover must lift further: {hover:.2} > {rest:.2}"
        );
        assert!(
            pressed > hover,
            "{name} pressed must remain visible: {pressed:.2} > {hover:.2}"
        );
        for state in [
            theme.secondary_button,
            theme.secondary_button_hover,
            theme.secondary_button_pressed,
        ] {
            assert!(
                contrast(theme.secondary_button_text, state) >= 4.5,
                "{name} secondary button text must meet AA on every state"
            );
        }
    }
}

#[test]
fn placeholder_text_meets_aa_on_input_field() {
    for (name, theme) in builtin_themes() {
        let ratio = contrast(theme.placeholder_text, theme.input_background);
        assert!(
            ratio >= 4.5,
            "{name} placeholder on input field: {ratio:.2}"
        );
    }
}

#[test]
fn destructive_button_text_meets_aa_in_every_state() {
    for (name, theme) in builtin_themes() {
        for (state, background) in [
            ("rest", theme.destructive_button),
            ("hover", theme.destructive_button_hover),
            ("pressed", theme.destructive_button_pressed),
        ] {
            let ratio = contrast(theme.destructive_text, background);
            assert!(
                ratio >= 4.5,
                "{name} destructive_text on {state} surface must meet AA: {ratio:.2}"
            );
        }
    }
}

#[test]
fn input_field_borders_are_clearly_visible() {
    let dark = Theme::dark();
    let dark_edge = composite(dark.input_border, dark.surface);
    let dark_ratio = contrast(dark_edge, dark.surface);
    assert!(
        dark_ratio >= 2.0,
        "dark input border against surface: {dark_ratio:.2}"
    );

    let light = Theme::light();
    let light_edge = composite(light.input_border, light.surface);
    let light_ratio = contrast(light_edge, light.surface);
    assert!(
        light_ratio >= 1.5,
        "light input border against surface: {light_ratio:.2}"
    );
}
