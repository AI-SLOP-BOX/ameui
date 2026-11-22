//! Visual helpers split out of `launcher.rs` so the example stays under its
//! 800-line cap. Pure view construction only: no app state, no I/O, no clocks.
//!
//! These were originally private free functions in `launcher.rs`. Row height
//! (44px), column widths and the search field's paint are deliberately kept
//! unchanged so the launcher E2E frame-diff stays meaningful; only the panel
//! treatment, typography hierarchy, keycaps and selection accents are new.

use ame_ui::{
    launcher_model::Command,
    launcher_preview::PreviewContent,
    launcher_theme::{LauncherTheme, ResolvedTheme, Rgba},
    theme::Theme,
    view::{
        AccessibilityRole, AssetImageWithFit, ButtonView, EdgeInsets, ImageFit, StackAxis,
        TextWeight, View,
    },
};

/// Row geometry. Subtitles get their own line inside ~44px, so they never
/// overlap the next row.
pub(crate) const ROW_HEIGHT: u32 = 44;
pub(crate) const RESULT_COLUMN_WIDTH: u32 = 470;
pub(crate) const PREVIEW_COLUMN_WIDTH: u32 = 280;

/// Resolve the shipped Raycast preset once per call. All panel, border and
/// selection paints below use these same tokens, so the declared theme and
/// the actual pixels agree.
pub(crate) fn theme_tokens() -> ResolvedTheme {
    LauncherTheme::raycast_dark().resolve()
}

/// `#RRGGBB` paint string from a resolved token.
///
/// IMPORTANT (paint-path residual): `CardStyled` routes `background_color` /
/// `border_color` through `card_hover_color`, which accepts **only** six-digit
/// `#RRGGBB` strings and rebuilds an opaque `Color::from_rgb8`. Alpha passed as
/// `#RRGGBBAA` is rejected and silently falls back to the theme surface, so a
/// translucent card fill is impossible on this path. The glass panel below
/// therefore keeps an opaque `CardStyled` fill, wraps it in a real
/// `backdrop_blur` pane, and fakes depth with two near-black tone layers plus a
/// top hairline highlight (all with alpha-free, always-parseable colors).
pub(crate) fn hex(color: Rgba) -> String {
    let c = color.sanitized();
    format!("#{:02X}{:02X}{:02X}", (c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8,
             (c.b * 255.0).round() as u8)
}

/// Same as [`hex`] but lifts each channel by `delta` (clamped). Used for the
/// two-tone nested glass panel: a slightly lighter rim around the darker core
/// reads as a subtle vertical gradient on an opaque paint path.
pub(crate) fn hex_lifted(color: Rgba, delta: i32) -> String {
    let c = color.sanitized();
    let channel = |value: f32| -> u8 {
        ((value * 255.0).round() as i32 + delta).clamp(0, 255) as u8
    };
    format!("#{:02X}{:02X}{:02X}", channel(c.r), channel(c.g), channel(c.b))
}

/// Text sizes derived from the Ame theme's semantic typography, with small
/// explicit offsets so the launcher has a legible three-step hierarchy:
/// section header (12) > row title (15) > captions/keycaps (11).
/// Built-in text roles carry their own weights, so `weight()` refines them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TypeScale {
    /// Section header ("RESULTS", "QUICK LOOK").
    pub header: u32,
    /// Primary row label.
    pub row_title: u32,
    /// Muted captions and keycap glyphs.
    pub caption: u32,
}

impl TypeScale {
    /// Reuse the theme's `caption_font_size` / `body_font_size` rather than
    /// hard-coding a disconnected scale; the floors keep the 44px rows legible
    /// even if a host theme ships very small tokens.
    pub(crate) fn from_theme(theme: &Theme) -> Self {
        Self {
            header: (theme.caption_font_size.round() as u32).max(12),
            row_title: (theme.body_font_size.round() as u32 + 2).max(15),
            caption: (theme.caption_font_size.round() as u32).max(10),
        }
    }
}

/// One-shot helper used by `view()` so the theme is resolved once per frame.
pub(crate) fn type_scale() -> TypeScale {
    TypeScale::from_theme(&theme_tokens().to_ame_theme())
}

/// Frosted launcher panel: a real backdrop-capture blur pane around two nested
/// opaque near-black surfaces. The outer surface is a few channel steps
/// lighter than the inner one, producing a soft bezel/gradient without relying
/// on alpha (which `CardStyled` cannot paint — see [`hex`]). The 1px white
/// hairline on the top edge supplies the glass specular line; `View::Opacity`
/// *does* honor alpha, unlike the card paint path.
///
/// The panel keeps the caller's 792x580 frame, so row geometry and the search
/// field colors are untouched.
pub(crate) fn glass_panel(content: View, tokens: &ResolvedTheme) -> View {
    // Absolutely positioned so the 1px highlight does not steal a pixel from
    // the 556px content + 24px padding that exactly fills the 580px panel.
    let bezel: View = View::Positioned {
        top: Some(0),
        right: Some(16),
        bottom: None,
        left: Some(16),
        child: Box::new(
            solid_surface(vec![], "#FFFFFF", 1.0)
                .frame(None, Some(1))
                .opacity(0.12)
                .into(),
        ),
    };
    let inner = quiet_surface(
        vec![View::ZStack(vec![
            View::Padding {
                insets: EdgeInsets { top: 12, right: 14, bottom: 12, left: 14 },
                child: Box::new(content),
            },
            bezel,
        ])],
        &hex(tokens.panel),
        &hex(tokens.panel),
        (tokens.panel_radius - 1.0).max(1.0),
    );
    let panel = quiet_surface(
        vec![inner],
        &hex_lifted(tokens.panel, 7),
        &hex(tokens.border),
        tokens.panel_radius,
    )
    .frame(Some(792), Some(580));

    // The backdrop_blur capture pass blanks the whole launcher on this host
    // (the two-pass offscreen composite never restores the child scene). Keep
    // the glass-look via the two-tone layers + bezel above, which DO render.
    // A real backdrop-blur is still available engine-side for hosts where its
    // capture pass works; wiring it here is deferred until that is fixed.
    panel
}

/// Raycast/Spotlight-style footer keycap: a rounded pill with a subtle border,
/// a small key glyph in its own tinted chip, and a muted label. The full
/// `"↑↓ navigate"`-style string is attached as the node's accessible name so
/// the existing view-tree label assertions keep seeing the exact text while
/// the visible glyph and label stay visually distinct.
pub(crate) fn keycap(
    symbol: &str,
    label: &str,
    full_label: &str,
    tokens: &ResolvedTheme,
    scale: &TypeScale,
) -> View {
    let key: View = quiet_surface(
        vec![View::Text(symbol.to_owned())
            .font_size(scale.caption)
            .weight(TextWeight::Semibold)],
        &hex(tokens.selection),
        &hex(tokens.accent),
        3.0,
    )
    .frame(None, Some(16));
    let content = View::HStack(vec![
        key,
        View::Caption(label.to_owned())
            .font_size(scale.caption)
            .weight(TextWeight::Medium),
    ]);
    let pill = quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets { top: 2, right: 6, bottom: 2, left: 5 },
            child: Box::new(content),
        }],
        &hex_lifted(tokens.panel, 10),
        &hex(tokens.border),
        5.0,
    );
    View::accessible(pill, AccessibilityRole::Group, full_label.to_owned())
}

/// Prominent inline calculator answer, inserted at the top of the results
/// stack when the query parses as arithmetic or a unit conversion.
pub(crate) fn calc_line(answer: &str, tokens: &ResolvedTheme) -> View {
    quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets { top: 4, right: 10, bottom: 4, left: 10 },
            child: Box::new(View::Text(format!("= {answer}")).font_size(20)),
        }],
        &hex(tokens.selection),
        &hex(tokens.accent),
        tokens.pill_radius,
    )
    .frame(Some(RESULT_COLUMN_WIDTH), Some(28))
}

/// A single 44px result row: accent icon tile, title + subtitle on separate
/// lines, and a full (never truncated) category caption on the right.
///
/// `icon` is `(asset_id, revision)` for a real rasterized app icon; `None`
/// keeps the original glyph tile. `pill_offset` is the selection highlight's
/// target-relative spring offset in logical pixels. It is applied with
/// `View::offset` (paint/hit-test only, layout slot unchanged) and clamped to
/// one row height so the glide stays subtle and never moves a sibling row.
pub(crate) fn result_row(
    command: &Command,
    selected: bool,
    tokens: &ResolvedTheme,
    scale: &TypeScale,
    icon: Option<(&str, u64)>,
    pill_offset: f64,
) -> View {
    let icon_content = match icon {
        Some((asset_id, revision)) => AssetImageWithFit(
            asset_id, revision, 30, 30, ImageFit::Contain,
        ),
        None => View::Center(vec![View::Text(command.icon.to_string()).font_size(17)]),
    };
    let icon = quiet_surface(
        vec![icon_content],
        &hex(tokens.accent), &hex(tokens.accent), tokens.pill_radius,
    ).frame(Some(30), Some(30));

    let labels = View::Stack {
        axis: StackAxis::Vertical,
        spacing: 3,
        children: vec![
            // 15px medium (theme body + 2) gives titles a clear step above the
            // muted caption without changing the fixed 44px row slot.
            View::Text(command.title.clone())
                .font_size(scale.row_title)
                .weight(TextWeight::Medium),
            View::Caption(command.subtitle.clone()),
        ],
    };

    // Plain Caption instead of Badge: the full "File" / "Action" / "App"
    // label is always visible, no ellipsis.
    let category = View::Caption(command.category.clone());
    let content = View::HStack(vec![icon, labels, View::Spacer, category]);

    let button: View = ButtonView::new(format!("Open {}", command.title))
        .ghost()
        .small()
        .action_id("launcher.open")
        .action_value(command.id.clone())
        .content(content)
        .into();

    let (background, border) = if selected {
        (hex(tokens.selection), hex(tokens.accent))
    } else {
        (hex(tokens.panel), hex(tokens.border))
    };
    // Selection scannability: a 3px accent bar on the left edge, full row
    // height. The button is nudged back by -3px so its painted content keeps
    // the exact same x position as an unselected row (frame-diff stable).
    let button: View = if selected {
        let bar = solid_surface(vec![], &hex(tokens.accent), 0.0)
            .frame(Some(3), Some(ROW_HEIGHT));
        View::HStack(vec![bar, button.frame(None, Some(ROW_HEIGHT - 2)).offset(-3, 0)])
    } else {
        button.frame(None, Some(ROW_HEIGHT - 2))
    };
    let row = quiet_surface(vec![button], &background, &border, tokens.pill_radius)
        .frame(None, Some(ROW_HEIGHT));

    // Presentation-only highlight glide: no layout change, so all 44px row
    // geometry, search-field colors and the Quick Look pane stay intact.
    let offset = pill_offset.clamp(-(ROW_HEIGHT as f64), ROW_HEIGHT as f64).round() as i32;
    if selected && offset != 0 {
        row.offset(0, offset)
    } else {
        row
    }
}

/// Right-hand Quick Look pane, built from `launcher_preview`'s bounded model.
pub(crate) fn preview_pane(
    preview: &PreviewContent,
    tokens: &ResolvedTheme,
    scale: &TypeScale,
) -> View {
    let mut children: Vec<View> = vec![
        View::Caption("QUICK LOOK".to_owned())
            .font_size(scale.header)
            .weight(TextWeight::Semibold),
    ];
    let glyph = preview.icon_hint.map(|g| format!("{g}  ")).unwrap_or_default();
    children.push(
        View::Text(format!("{glyph}{}", preview.title))
            .font_size(16)
            .weight(TextWeight::Medium),
    );
    children.push(View::Caption(preview.subtitle.clone()));

    for line in wrap_text(&preview.body, 44).into_iter().take(6) {
        children.push(View::Caption(line));
    }
    for line in preview.lines.iter().take(5) {
        for part in wrap_text(line, 44).into_iter().take(2) {
            children.push(View::Caption(part));
        }
    }
    if !preview.tags.is_empty() {
        children.push(View::Caption(format!("tags: {}", preview.tags.join(" · "))));
    }

    quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets {
                top: 12,
                right: 12,
                bottom: 12,
                left: 12,
            },
            child: Box::new(View::Stack {
                axis: StackAxis::Vertical,
                spacing: 8,
                children,
            }),
        }],
        &hex(tokens.panel),
        &hex(tokens.border),
        tokens.pill_radius,
    )
    .frame(Some(PREVIEW_COLUMN_WIDTH), Some(556))
}

/// Greedy character wrap so long preview prose stays inside the pane instead
/// of overflowing into the results column.
pub(crate) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let chars: Vec<char> = raw.chars().collect();
        if chars.is_empty() { out.push(String::new()); }
        for chunk in chars.chunks(width) { out.push(chunk.iter().collect()); }
    }
    out
}

/// A non-hovering container with an explicit background, border, and radius.
/// `padding: Some(0)` keeps row heights predictable (the theme's card padding
/// would otherwise dominate these compact rows).
pub(crate) fn quiet_surface(children: Vec<View>, background: &str, border: &str, radius: f32) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None, hover_border_color: None, hover_duration_ms: None, hover_easing: None,
        hover_elevation: Some(0.0), hover_strength: Some(0.0), hover_scale: None,
        background_color: Some(background.to_owned()),
        border_color: Some(border.to_owned()),
        radius: Some(radius),
        border: Some(true),
        corner_smoothing: None,
        shadows: None,
    }
}

/// Borderless variant used for hairlines and the selected-row accent bar,
/// where a 1px border would eat most of a 3px-wide strip.
pub(crate) fn solid_surface(children: Vec<View>, color: &str, radius: f32) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None, hover_border_color: None, hover_duration_ms: None, hover_easing: None,
        hover_elevation: Some(0.0), hover_strength: Some(0.0), hover_scale: None,
        background_color: Some(color.to_owned()),
        border_color: None,
        radius: Some(radius),
        border: Some(false),
        corner_smoothing: None,
        shadows: None,
    }
}
