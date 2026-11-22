//! Pins for the Raycast-grade launcher visual theme preset library.
//!
//! Discriminating properties: the three presets resolve to distinct, stable
//! digests; every text/muted/accent/accent-text pair clears the WCAG AA floor
//! measured with the shared `oklch::contrast_ratio`; the resolved tokens are a
//! serializable JSON spec; density changes concrete geometry; and hostile
//! (NaN/infinite/out-of-range) inputs resolve to fully finite tokens.

use ame_ui::launcher_theme::{LauncherDensity, LauncherTheme, MIN_TEXT_CONTRAST, Rgba};
use ame_ui::oklch::contrast_ratio;

const ALL: [LauncherTheme; 3] = [
    LauncherTheme::spotlight_dark(),
    LauncherTheme::raycast_dark(),
    LauncherTheme::high_contrast(),
];

/// PIN: the three presets are genuinely distinct and each is identified by a
/// deterministic 128-bit digest. A stub that ignored the config would collapse
/// all digests to one value; a random/clock-seeded hash would not be stable.
#[test]
fn presets_are_distinct_and_deterministic() {
    let digests: Vec<_> = ALL.iter().map(|p| p.digest()).collect();

    for (i, preset) in ALL.iter().enumerate() {
        let resolved = preset.resolve();
        assert_eq!(resolved.name, preset.name);
        assert_eq!(resolved.digest(), digests[i]);

        // Same input rebuilt independently gives a byte-identical digest,
        // repeated calls do not drift, and the hex form is canonical.
        let rebuilt = LauncherTheme {
            name: preset.name,
            ..*preset
        };
        for _ in 0..8 {
            assert_eq!(rebuilt.digest(), digests[i]);
        }
        let hex = digests[i].to_hex();
        assert_eq!(hex.len(), 32);
        assert_eq!(digests[i].as_bytes().len(), 16);
        assert_eq!(hex, digests[i].to_string());
        assert_eq!(digests[i].bit_distance(digests[i]), 0);
    }

    for i in 0..ALL.len() {
        for j in (i + 1)..ALL.len() {
            assert_ne!(ALL[i].name, ALL[j].name, "preset names must differ");
            assert_ne!(digests[i], digests[j], "preset digests must differ");
            assert!(
                digests[i].bit_distance(digests[j]) > 0,
                "distinct presets must flip digest bits"
            );
        }
    }
}

/// PIN: every readability pair in every preset clears the WCAG AA floor. The
/// ratios are cross-checked with the same `oklch::contrast_ratio` helper the
/// module reuses, so a stubbed `is_readable` cannot satisfy the pin alone.
#[test]
fn every_text_and_accent_pair_clears_contrast_floor() {
    assert_eq!(MIN_TEXT_CONTRAST, 4.5);

    for preset in ALL {
        let t = preset.resolve();
        assert!(
            t.is_readable(),
            "{} must be readable: {:?}",
            t.name,
            (
                t.text_contrast(),
                t.muted_contrast(),
                t.accent_contrast(),
                t.accent_text_contrast()
            )
        );
        assert!(t.is_valid(), "{} must be mountable", t.name);

        let measured = [
            ("text", contrast_ratio(t.panel.rgb(), t.text.rgb()), t.text_contrast()),
            (
                "muted",
                contrast_ratio(t.panel.rgb(), t.muted_text.rgb()),
                t.muted_contrast(),
            ),
            (
                "accent",
                contrast_ratio(t.panel.rgb(), t.accent.rgb()),
                t.accent_contrast(),
            ),
            (
                "accent_text",
                contrast_ratio(t.accent.rgb(), t.accent_text.rgb()),
                t.accent_text_contrast(),
            ),
        ];
        for (label, direct, helper) in measured {
            assert!(
                direct >= MIN_TEXT_CONTRAST,
                "{} {label} contrast {direct:.2} < {MIN_TEXT_CONTRAST}",
                t.name
            );
            assert!(
                (direct - helper).abs() < 1e-12,
                "{} {label} helper must use oklch::contrast_ratio",
                t.name
            );
        }
    }
}

/// PIN: `resolve()` produces concrete tokens that serialize to a JSON spec with
/// the palette, geometry and density fields present and finite.
#[test]
fn resolve_produces_a_serializable_json_spec() {
    for preset in ALL {
        let tokens = preset.resolve();
        let json = preset.resolve_json();
        // Both entry points describe the same resolved value.
        assert_eq!(
            json,
            serde_json::to_value(tokens).expect("tokens serialize"),
            "{} spec mismatch",
            tokens.name
        );

        assert_eq!(json["name"].as_str(), Some(tokens.name));
        assert!(json["panel"]["a"].as_f64().is_some(), "panel alpha present");
        assert!(json["border"].is_object(), "border color present");
        assert!(json["selection"].is_object(), "selection pill present");
        assert!(json["accent"].is_object(), "accent present");
        assert!(json["muted_text"].is_object(), "muted text present");
        assert!(json["glass_blur"].as_f64().is_some(), "glass blur present");
        assert!(json["shadow_blur"].as_f64().is_some(), "shadow present");
        assert!(json["panel_radius"].as_f64().is_some(), "radius present");
        assert_eq!(
            json["density"].as_str(),
            Some(match tokens.density {
                LauncherDensity::Compact => "Compact",
                LauncherDensity::Spacious => "Spacious",
            })
        );
    }
}

/// PIN: the three presets are not merely differently named — their palettes
/// and geometry genuinely differ (a stub that reused one palette fails here).
#[test]
fn presets_have_distinct_palettes_and_geometry() {
    let a = LauncherTheme::spotlight_dark().resolve();
    let b = LauncherTheme::raycast_dark().resolve();
    let c = LauncherTheme::high_contrast().resolve();

    assert_ne!(a.panel.rgb(), b.panel.rgb());
    assert_ne!(a.accent.rgb(), b.accent.rgb());
    assert_ne!(a.panel_radius, b.panel_radius);
    assert_ne!(a.density, b.density);

    // High contrast is opaque, blur-free, heavily bordered, and uses a pure
    // black-on-white pair rather than a translucent frosted fill.
    assert_eq!(c.panel.a, 1.0);
    assert_eq!(c.glass_blur, 0.0);
    assert_eq!(c.shadow_blur, 0.0);
    assert_eq!(c.panel.rgb(), [0.0, 0.0, 0.0]);
    assert_eq!(c.text.rgb(), [1.0, 1.0, 1.0]);
    assert!(c.border_width > a.border_width);
    assert!(a.panel.a < 1.0 && b.panel.a < 1.0, "dark presets translucent");
}

/// PIN: compact/spacious density changes concrete radii and padding while
/// leaving text/verbs (colors, accent) untouched.
#[test]
fn density_changes_concrete_geometry_only() {
    let base = LauncherTheme::spotlight_dark();
    let compact = LauncherTheme {
        density: LauncherDensity::Compact,
        ..base
    }
    .resolve();
    let spacious = LauncherTheme {
        density: LauncherDensity::Spacious,
        ..base
    }
    .resolve();

    assert!(compact.density_scale < spacious.density_scale);
    assert!(compact.panel_radius < spacious.panel_radius);
    assert!(compact.pill_radius < spacious.pill_radius);
    assert!(compact.panel_padding_x < spacious.panel_padding_x);
    assert!(compact.panel_padding_y < spacious.panel_padding_y);
    assert_eq!(compact.text, spacious.text, "density must not change text");
    assert_eq!(compact.accent, spacious.accent);
    assert_eq!(compact.panel, spacious.panel);
    assert_ne!(compact.digest(), spacious.digest());
}

/// PIN: hostile inputs (NaN / ±infinity / out-of-range) resolve to fully finite,
/// in-range tokens, and their digests are stable across calls and NaN payloads.
#[test]
fn hostile_inputs_are_finite_safe_and_digests_stay_stable() {
    let hostile = LauncherTheme {
        name: "hostile",
        panel: Rgba::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY),
        border: Rgba::new(f32::NAN, -3.0, 9.0, f32::NAN),
        border_width: f32::NAN,
        selection: Rgba::new(-1.0, f32::INFINITY, 2.0, -2.0),
        accent: Rgba::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN),
        accent_text: Rgba::new(f32::INFINITY, f32::NEG_INFINITY, 0.0, 1.0),
        text: Rgba::new(f32::NAN, 1.0, 0.0, 1.0),
        muted_text: Rgba::new(0.5, f32::INFINITY, f32::NAN, 1.0),
        panel_radius: f32::INFINITY,
        pill_radius: f32::NAN,
        shadow_blur: f32::NEG_INFINITY,
        shadow_opacity: f32::INFINITY,
        glass_blur: f32::NAN,
        density: LauncherDensity::Compact,
    };

    let t = hostile.resolve();
    assert!(t.is_finite(), "all resolved fields must be finite/in range: {t:?}");
    for color in [
        t.panel,
        t.border,
        t.selection,
        t.accent,
        t.accent_text,
        t.text,
        t.muted_text,
    ] {
        assert!(color.is_finite(), "hostile color leaked: {color:?}");
    }
    for value in [
        t.border_width,
        t.panel_radius,
        t.pill_radius,
        t.control_radius,
        t.panel_padding_x,
        t.panel_padding_y,
        t.shadow_blur,
        t.shadow_opacity,
        t.glass_blur,
        t.density_scale,
    ] {
        assert!(value.is_finite(), "hostile length leaked: {value}");
    }

    // Same hostile input yields the same digest on every call: NaN payloads
    // cannot split an otherwise identical identity.
    let first = hostile.digest();
    for _ in 0..8 {
        assert_eq!(hostile.digest(), first);
    }
    assert_eq!(hostile.resolve().digest(), first);
}

/// PIN: a single-field change is visible in the digest (no field is dropped).
#[test]
fn digest_is_sensitive_to_every_field_family() {
    let base = LauncherTheme::spotlight_dark();
    let baseline = base.digest();

    let changed = [
        ("name", LauncherTheme { name: "renamed", ..base }),
        ("panel", LauncherTheme { panel: Rgba::new(0.12, 0.11, 0.13, 0.72), ..base }),
        ("border", LauncherTheme { border: Rgba::new(0.36, 0.36, 0.40, 0.90), ..base }),
        ("selection", LauncherTheme { selection: Rgba::new(0.21, 0.42, 0.85, 0.45), ..base }),
        ("accent", LauncherTheme { accent: Rgba::new(0.30, 0.59, 1.0, 1.0), ..base }),
        ("text", LauncherTheme { text: Rgba::new(0.95, 0.96, 0.98, 1.0), ..base }),
        ("muted", LauncherTheme { muted_text: Rgba::new(0.65, 0.67, 0.72, 1.0), ..base }),
        ("radius", LauncherTheme { panel_radius: 13.0, ..base }),
        ("shadow", LauncherTheme { shadow_opacity: 0.51, ..base }),
        ("glass", LauncherTheme { glass_blur: 25.0, ..base }),
        ("density", LauncherTheme { density: LauncherDensity::Compact, ..base }),
    ];
    for (label, theme) in changed {
        assert_ne!(
            theme.digest(),
            baseline,
            "changing {label} must change the digest"
        );
    }
}

/// PIN: the resolved tokens map onto a real AmeUI Theme for the key fields.
#[test]
fn to_ame_theme_maps_key_tokens() {
    let t = LauncherTheme::spotlight_dark().resolve();
    let theme = t.to_ame_theme();

    let accent = theme.accent.to_rgba8();
    let expected = t.accent;
    assert_eq!(
        (accent.r, accent.g, accent.b, accent.a),
        (
            (expected.r * 255.0).round() as u8,
            (expected.g * 255.0).round() as u8,
            (expected.b * 255.0).round() as u8,
            (expected.a * 255.0).round() as u8,
        )
    );
    assert_eq!(theme.density, ame_ui::theme::UiDensity::Comfortable);
    assert!((theme.panel_radius - t.panel_radius as f64).abs() < 1e-9);
    assert_eq!(theme.selection, t.to_ame_theme().selection, "mapping is pure");

    let compact = LauncherTheme::raycast_dark().resolve().to_ame_theme();
    assert_eq!(compact.density, ame_ui::theme::UiDensity::Compact);
}
